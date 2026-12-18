use std::time::Duration;

use hot_engine::{LatencySnapshot, LatencyTracker, DEFAULT_LATENCY_SAMPLES};
use hot_engine_api::PluginId;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

// --------------------------------------------------
// 基础
// --------------------------------------------------

#[test]
fn test_default_capacity() {
    assert_eq!(LatencyTracker::new().capacity(), DEFAULT_LATENCY_SAMPLES);
}

#[test]
fn test_zero_capacity_is_clamped_to_one() {
    assert_eq!(LatencyTracker::with_capacity(0).capacity(), 1);
}

#[test]
fn test_empty_tracker_has_no_snapshot() {
    let tracker = LatencyTracker::new();

    assert!(tracker.snapshot(&plugin("a")).is_err());
    assert!(tracker.snapshots().is_empty());
    assert_eq!(tracker.to_text(), "latency: no samples");
}

// --------------------------------------------------
// 分位数
// --------------------------------------------------

#[test]
fn test_percentiles_of_uniform_samples() {
    let tracker = LatencyTracker::with_capacity(100);
    let id = plugin("a");

    for millis in 1..=100 {
        tracker.record(&id, Duration::from_millis(millis));
    }

    let snapshot = tracker.snapshot(&id).unwrap();

    assert_eq!(snapshot.samples, 100);
    assert_eq!(snapshot.p50, Duration::from_millis(50));
    assert_eq!(snapshot.p90, Duration::from_millis(90));
    assert_eq!(snapshot.p95, Duration::from_millis(95));
    assert_eq!(snapshot.p99, Duration::from_millis(99));
    assert_eq!(snapshot.min, Duration::from_millis(1));
    assert_eq!(snapshot.max, Duration::from_millis(100));
}

#[test]
fn test_single_sample_reports_same_value_everywhere() {
    let tracker = LatencyTracker::new();
    let id = plugin("a");

    tracker.record(&id, Duration::from_millis(7));

    let snapshot = tracker.snapshot(&id).unwrap();

    assert_eq!(snapshot.samples, 1);
    assert_eq!(snapshot.p50, Duration::from_millis(7));
    assert_eq!(snapshot.p99, Duration::from_millis(7));
    assert_eq!(snapshot.min, snapshot.max);
}

#[test]
fn test_long_tail_is_visible_in_p99_but_not_in_average() {
    let tracker = LatencyTracker::with_capacity(100);
    let id = plugin("a");

    for _ in 0..99 {
        tracker.record(&id, Duration::from_millis(1));
    }

    tracker.record(&id, Duration::from_millis(1_000));

    let snapshot = tracker.snapshot(&id).unwrap();

    assert_eq!(snapshot.p50, Duration::from_millis(1));
    assert_eq!(snapshot.max, Duration::from_millis(1_000));
    assert!(
        snapshot.max_over_p50() > 100.0,
        "long tail must be visible via max/p50 ratio"
    );
}

#[test]
fn test_max_over_p50_is_zero_for_empty() {
    let snapshot = LatencySnapshot {
        plugin_id: "a".to_string(),
        samples: 0,
        p50: Duration::ZERO,
        p90: Duration::ZERO,
        p95: Duration::ZERO,
        p99: Duration::ZERO,
        max: Duration::ZERO,
        min: Duration::ZERO,
    };

    assert_eq!(snapshot.max_over_p50(), 0.0);
    assert_eq!(snapshot.tail_ratio(), 0.0);
}

// --------------------------------------------------
// 环形缓冲
// --------------------------------------------------

#[test]
fn test_ring_keeps_only_latest_samples() {
    let tracker = LatencyTracker::with_capacity(3);
    let id = plugin("a");

    for millis in 1..=10 {
        tracker.record(&id, Duration::from_millis(millis));
    }

    let snapshot = tracker.snapshot(&id).unwrap();

    assert_eq!(snapshot.samples, 3, "ring must cap at its capacity");
    assert_eq!(snapshot.min, Duration::from_millis(8));
    assert_eq!(snapshot.max, Duration::from_millis(10));
}

// --------------------------------------------------
// 多插件隔离
// --------------------------------------------------

#[test]
fn test_plugins_are_isolated() {
    let tracker = LatencyTracker::new();

    tracker.record(&plugin("a"), Duration::from_millis(10));
    tracker.record(&plugin("b"), Duration::from_millis(20));

    assert_eq!(
        tracker.snapshot(&plugin("a")).unwrap().p50,
        Duration::from_millis(10)
    );
    assert_eq!(
        tracker.snapshot(&plugin("b")).unwrap().p50,
        Duration::from_millis(20)
    );
    assert_eq!(tracker.tracked_plugins(), 2);
}

#[test]
fn test_snapshots_are_sorted_by_plugin_id() {
    let tracker = LatencyTracker::new();

    tracker.record(&plugin("c"), Duration::from_millis(1));
    tracker.record(&plugin("a"), Duration::from_millis(1));
    tracker.record(&plugin("b"), Duration::from_millis(1));

    let ids: Vec<String> = tracker
        .snapshots()
        .into_iter()
        .map(|snapshot| snapshot.plugin_id)
        .collect();

    assert_eq!(ids, vec!["a", "b", "c"]);
}

// --------------------------------------------------
// 重置与移除
// --------------------------------------------------

#[test]
fn test_reset_clears_samples_but_keeps_entry() {
    let tracker = LatencyTracker::new();
    let id = plugin("a");

    tracker.record(&id, Duration::from_millis(5));
    tracker.reset(&id).unwrap();

    assert!(tracker.snapshot(&id).is_err());
    assert_eq!(tracker.tracked_plugins(), 1);
}

#[test]
fn test_reset_unknown_plugin_fails() {
    let tracker = LatencyTracker::new();

    assert!(tracker.reset(&plugin("missing")).is_err());
}

#[test]
fn test_reset_all_clears_every_plugin() {
    let tracker = LatencyTracker::new();

    tracker.record(&plugin("a"), Duration::from_millis(1));
    tracker.record(&plugin("b"), Duration::from_millis(1));

    tracker.reset_all();

    assert!(tracker.snapshots().is_empty());
}

#[test]
fn test_remove_drops_the_entry() {
    let tracker = LatencyTracker::new();
    let id = plugin("a");

    tracker.record(&id, Duration::from_millis(1));

    assert!(tracker.remove(&id));
    assert!(!tracker.remove(&id));
    assert_eq!(tracker.tracked_plugins(), 0);
}

// --------------------------------------------------
// 文本
// --------------------------------------------------

#[test]
fn test_to_text_mentions_percentiles() {
    let tracker = LatencyTracker::new();
    let id = plugin("a");

    tracker.record(&id, Duration::from_millis(3));

    let text = tracker.to_text();

    assert!(text.contains("p50"));
    assert!(text.contains("p99"));
    assert!(text.contains("'a'"));
}
