use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hot_engine::{
    atomic_write, exists, file_size, fingerprint_of, read_text_limited, remove_if_exists,
    AlertEngine, AuditExporter, AuditLog, BreakerConfig, BreakerState, CallLimits, CallRequest,
    EngineEventKind, EngineOptions, EngineStats, EnvConfig, FileWatcher, HealthThresholds,
    InventoryEntry, LifecycleTracker, MetricsComparison, PluginHealth, PluginId, PluginInventory,
    SlidingWindow, TraceGenerator, WasmCatalog, WasmFileGuard,
};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hot-engine-test-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_wasm(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
    bytes.extend_from_slice(&[0u8; 24]);
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn fsx_writes_and_reads() {
    let dir = temp_dir("fsx");
    let path = dir.join("data.txt");

    atomic_write(&path, b"hello").unwrap();

    assert!(exists(&path));
    assert_eq!(file_size(&path).unwrap(), 5);
    assert_eq!(read_text_limited(&path, 1024).unwrap(), "hello");
    assert!(read_text_limited(&path, 2).is_err());
    assert!(remove_if_exists(&path).unwrap());
    assert!(!exists(&path));
}

#[test]
fn guard_accepts_valid_wasm() {
    let dir = temp_dir("guard");
    let path = write_wasm(&dir, "coupon-1.0.0.wasm");

    let info = WasmFileGuard::new(1024 * 1024).unwrap().validate(&path).unwrap();

    assert_eq!(info.size_bytes, 32);
    assert!(info.is_version_1());
    assert_ne!(info.fingerprint, 0);
}

#[test]
fn guard_rejects_broken_files() {
    let dir = temp_dir("guard-bad");
    let bad = dir.join("bad.wasm");
    fs::write(&bad, b"not-a-wasm-file").unwrap();

    assert!(WasmFileGuard::new(1024 * 1024).unwrap().validate(&bad).is_err());
    assert!(WasmFileGuard::new(1024 * 1024)
        .unwrap()
        .validate(&dir.join("missing.wasm"))
        .is_err());
    assert!(WasmFileGuard::new(1024 * 1024)
        .unwrap()
        .validate(&write_wasm(&dir, "ok.wasm"))
        .is_ok());
    assert!(WasmFileGuard::new(8).unwrap().validate(&write_wasm(&dir, "big.wasm")).is_err());
}

#[test]
fn guard_fingerprint_is_stable() {
    let dir = temp_dir("fingerprint");
    let path = write_wasm(&dir, "coupon-1.0.0.wasm");

    let first = fingerprint_of(&path).unwrap();
    let second = fingerprint_of(&path).unwrap();

    assert_eq!(first, second);
}

#[test]
fn catalog_scans_directory() {
    let dir = temp_dir("catalog");

    write_wasm(&dir, "coupon-1.0.0.wasm");
    write_wasm(&dir, "coupon-1.1.0.wasm");
    fs::write(dir.join("readme.txt"), b"skip me").unwrap();

    let report = WasmCatalog::default().scan(&dir).unwrap();

    assert_eq!(report.len(), 2);
    assert!(report.skipped.is_empty());
    assert!(report.plugin_ids().contains(&"coupon".to_string()));
    let latest = report.latest("coupon").expect("latest entry");
    assert_eq!(latest.version.as_deref(), Some("1.1.0"));
}

#[test]
fn inventory_round_trips_text() {
    let mut inventory = PluginInventory::new();

    inventory
        .upsert(InventoryEntry::new("coupon", "/tmp/coupon.wasm").unwrap())
        .unwrap();
    inventory
        .upsert(InventoryEntry::new("order", "/tmp/order.wasm").unwrap())
        .unwrap();

    let text = inventory.to_text();
    let parsed = PluginInventory::parse(&text).unwrap();

    assert_eq!(parsed.len(), 2);
    assert!(parsed.contains("coupon"));
    assert_eq!(
        parsed.get("order").map(|entry| entry.wasm_path.clone()),
        Some("/tmp/order.wasm".to_string())
    );
}

#[test]
fn inventory_rejects_invalid_plugin_id() {
    assert!(InventoryEntry::new("", "/tmp/a.wasm").is_err());
    assert!(PluginInventory::parse("[plugin.]\npath = /tmp/a.wasm").is_err());
}

#[test]
fn call_request_validates_input() {
    let request = CallRequest::with_limits(
        PluginId::from("coupon"),
        "apply",
        b"{}".to_vec(),
        CallLimits::default(),
    )
    .unwrap();
    assert_eq!(request.function(), "apply");

    assert!(CallRequest::with_limits(
        PluginId::from(""),
        "apply",
        Vec::new(),
        CallLimits::default()
    )
    .is_err());
    assert!(CallRequest::with_limits(
        PluginId::from("coupon"),
        "",
        Vec::new(),
        CallLimits::default()
    )
    .is_err());
    assert!(CallRequest::with_limits(
        PluginId::from("coupon"),
        "a".repeat(200).as_str(),
        Vec::new(),
        CallLimits::default()
    )
    .is_err());
}

#[test]
fn audit_records_and_exports() {
    let log = AuditLog::new(8);
    let plugin = PluginId::from("coupon");

    log.record(EngineEventKind::Load, &plugin, None);
    log.record(EngineEventKind::Call, &plugin, None);
    log.record(
        EngineEventKind::CallFailed,
        &plugin,
        Some("boom".to_string()),
    );

    assert_eq!(log.len(), 3);
    assert_eq!(log.failures().len(), 1);
    assert_eq!(log.recent(2).len(), 2);
    assert_eq!(log.for_plugin(&plugin).len(), 3);

    let jsonl = AuditExporter::new().to_jsonl(&log.recent(10));

    assert!(jsonl.contains("\"plugin\":\"coupon\""));
    assert!(jsonl.lines().count() >= 3);
}

#[test]
fn stats_track_success_and_failure() {
    let stats = EngineStats::new();
    let plugin = PluginId::from("coupon");

    stats.record_success(&plugin, Duration::from_millis(10));
    stats.record_success(&plugin, Duration::from_millis(20));
    stats.record_failure(&plugin, Duration::from_millis(5), "boom");

    let snapshot = stats.snapshot(&plugin).unwrap();

    assert_eq!(snapshot.total_calls, 3);
    assert_eq!(snapshot.successful_calls, 2);
    assert_eq!(snapshot.failed_calls, 1);
    assert!(snapshot.failure_rate() > 0.3);
    assert!(snapshot.average_duration().is_some());
}

#[test]
fn metrics_comparison_detects_changes() {
    let before = EngineStats::new();
    let after = EngineStats::new();
    let plugin = PluginId::from("coupon");

    before.record_success(&plugin, Duration::from_millis(10));
    after.record_success(&plugin, Duration::from_millis(10));
    after.record_failure(&plugin, Duration::from_millis(5), "boom");

    let comparison = MetricsComparison::compare(&before.snapshots(), &after.snapshots());

    assert_eq!(comparison.entries.len(), 1);
    assert!(comparison.regressions(0.1).len() == 1);
}

#[test]
fn alert_rules_evaluate_snapshots() {
    let stats = EngineStats::new();
    let plugin = PluginId::from("coupon");

    for _ in 0..20 {
        stats.record_failure(&plugin, Duration::from_millis(5), "boom");
    }

    let engine = AlertEngine::default_rules().unwrap();
    let alerts = engine.evaluate(&stats.snapshots(), &[]);

    assert!(!alerts.is_empty());
    assert!(alerts.iter().all(|alert| !alert.describe().is_empty()));
}

#[test]
fn breaker_config_and_state() {
    let config = BreakerConfig::default();
    assert!(config.validate().is_ok());

    let invalid = BreakerConfig {
        enabled: true,
        failure_threshold: 0,
        success_threshold: 1,
        open_duration: Duration::from_secs(1),
    };
    assert!(invalid.validate().is_err());

    assert_eq!(BreakerState::Closed.as_str(), "closed");
    assert!(BreakerState::Open.is_open());
}

#[test]
fn health_thresholds_and_levels() {
    let thresholds = HealthThresholds::default();

    assert!(thresholds.validate().is_ok());
    assert_eq!(PluginHealth::Healthy.as_str(), "healthy");
    assert!(PluginHealth::Healthy.is_available());
    assert!(!PluginHealth::Tripped.is_available());
}

#[test]
fn lifecycle_tracks_plugins() {
    let tracker = LifecycleTracker::new();

    assert_eq!(tracker.tracked(), 0);
    assert!(!tracker.contains(&PluginId::from("coupon")));
}

#[test]
fn options_validate_and_render() {
    let options = EngineOptions::default();

    assert!(options.validate().is_ok());
    assert!(options.to_text().contains("engine options"));

    let mut broken = EngineOptions::default();
    broken.max_wasm_bytes = 0;
    assert!(broken.validate().is_err());
}

#[test]
fn env_config_reads_prefixed_variables() {
    let config = EnvConfig::capture("HOT_ENGINE_TEST_ABSENT_").unwrap();

    assert_eq!(config.get("anything"), None);
    assert!(config.get_u64("anything").is_err());
}

#[test]
fn fs_watch_detects_change() {
    let dir = temp_dir("watch");
    let path = dir.join("plugin.wasm");
    fs::write(&path, b"first").unwrap();

    let watcher = FileWatcher::new();
    watcher.register("coupon", &path).unwrap();

    assert!(watcher.refresh("coupon").unwrap().is_none());

    fs::write(&path, b"second-version").unwrap();

    assert!(watcher.refresh("coupon").unwrap().is_some());
    assert_eq!(watcher.tracked(), 1);
}

#[test]
fn sliding_window_counts_recent_events() {
    let window = SlidingWindow::new(Duration::from_secs(60)).unwrap();

    window.record();
    window.record();

    assert_eq!(window.count(), 2);
}

#[test]
fn trace_generator_is_monotonic() {
    let generator = TraceGenerator::new();

    let first = generator.next_id();
    let second = generator.next_id();

    assert_ne!(first, second);
    assert!(second.as_u64() > first.as_u64());
}
