use std::time::{Duration, SystemTime};

use hot_engine::{
    bytes_text, classify, decide, duration_text, parse_rfc3339, parse_version, percent_text, rfc3339,
    split_name, truncate_chars, BloomFilter, CanaryPolicy, IdempotencyCache, IniDocument, JsonObject,
    PluginId, PluginLocks, PluginQuota, QuotaTracker, RateLimit, RedactionPolicy, RetryPolicy,
    RetryQueue, RetryQueueConfig, TextTable, TokenBucket, TrustStore, UpgradeDecision, UpgradeLevel,
    UpgradePolicy, Version, VersionRange, DEFAULT_SECTION,
};

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn version_range_accepts_and_rejects() {
    let range = VersionRange::parse(">=1.0.0, <2.0.0").unwrap();

    assert!(range.matches(&version("1.0.0")));
    assert!(range.matches(&version("1.9.9")));
    assert!(!range.matches(&version("2.0.0")));
    assert!(!range.matches(&version("0.9.0")));
}

#[test]
fn version_range_supports_caret_and_tilde() {
    let caret = VersionRange::parse("^1.2.3").unwrap();
    assert!(caret.matches(&version("1.9.0")));
    assert!(!caret.matches(&version("2.0.0")));

    let tilde = VersionRange::parse("~1.2.3").unwrap();
    assert!(tilde.matches(&version("1.2.9")));
    assert!(!tilde.matches(&version("1.3.0")));

    let any = VersionRange::parse("*").unwrap();
    assert!(any.matches(&version("0.0.1")));
}

#[test]
fn version_range_rejects_invalid_text() {
    assert!(VersionRange::parse(">=abc").is_err());
    assert!(VersionRange::parse("").is_err());
}

#[test]
fn upgrade_classifies_levels() {
    assert!(matches!(
        classify("1.0.0", "1.0.1").unwrap(),
        UpgradeDecision::Apply {
            level: UpgradeLevel::Patch
        }
    ));
    assert!(matches!(
        classify("1.0.0", "1.1.0").unwrap(),
        UpgradeDecision::Apply {
            level: UpgradeLevel::Minor
        }
    ));
    assert!(matches!(
        classify("1.0.0", "2.0.0").unwrap(),
        UpgradeDecision::Apply {
            level: UpgradeLevel::Major
        }
    ));
    assert!(classify("1.0.0", "1.0.0").unwrap().is_apply() == false);
    assert!(classify("2.0.0", "1.0.0").unwrap().is_apply() == false);
    assert!(classify("bad", "1.0.0").is_err());
}

#[test]
fn upgrade_policy_gates_levels() {
    assert!(decide(UpgradePolicy::All, "1.0.0", "2.0.0").is_apply());
    assert!(decide(UpgradePolicy::PatchOnly, "1.0.0", "1.0.1").is_apply());
    assert!(decide(UpgradePolicy::PatchOnly, "1.0.0", "1.1.0").is_apply() == false);
    assert!(decide(UpgradePolicy::Manual, "1.0.0", "1.0.1").is_apply() == false);
}

#[test]
fn catalog_parses_file_names() {
    assert_eq!(
        split_name("coupon-1.2.3.wasm"),
        ("coupon".to_string(), Some("1.2.3".to_string()))
    );
    assert_eq!(split_name("coupon.wasm"), ("coupon".to_string(), None));
    assert_eq!(parse_version("1.2.3"), Some((1, 2, 3)));
    assert_eq!(parse_version("1.2"), None);
    assert_eq!(parse_version("v1.2.3"), None);
}

#[test]
fn ini_parses_sections_and_values() {
    let text = "[engine]\nmax_calls = 10\n# comment\n\n[plugin.coupon]\npath = /tmp/coupon.wasm\n";
    let document = IniDocument::parse(text).unwrap();

    assert_eq!(document.get("engine", "max_calls"), Some("10"));
    assert_eq!(document.get("plugin.coupon", "path"), Some("/tmp/coupon.wasm"));
    assert_eq!(document.get("engine", "missing"), None);
}

#[test]
fn ini_reports_invalid_input() {
    assert!(IniDocument::parse("[engine\nmax_calls = 1").is_err());
    let loose = IniDocument::parse("key_without_section = 1").unwrap();
    assert_eq!(loose.get(DEFAULT_SECTION, "key_without_section"), Some("1"));
    assert!(IniDocument::parse("[engine]\nno_equals_sign").is_err());
}

#[test]
fn json_builder_escapes_text() {
    let mut object = JsonObject::new();
    object.set_text("plugin", "coupon").unwrap();
    object.set_text("note", "line1\nline2 \"quoted\"").unwrap();

    let json = object.to_json();

    assert!(json.starts_with('{'));
    assert!(json.contains("\"plugin\":\"coupon\""));
    assert!(json.contains("\\n"));
    assert!(json.contains("\\\""));
}

#[test]
fn bloom_filter_detects_membership() {
    let mut filter = BloomFilter::new(100, 0.01).unwrap();

    filter.insert("coupon");
    filter.insert("order");

    assert!(filter.contains("coupon"));
    assert!(filter.contains("order"));
    assert!(!filter.contains("definitely-absent-value"));
    assert_eq!(filter.inserted(), 2);
}

#[test]
fn bloom_filter_rejects_invalid_parameters() {
    assert!(BloomFilter::new(0, 0.01).is_err());
    assert!(BloomFilter::new(10, 0.0).is_err());
    assert!(BloomFilter::new(10, 1.0).is_err());
}

#[test]
fn canary_policy_uses_percentage() {
    assert!(CanaryPolicy::new(100).unwrap().admits("coupon"));
    assert!(!CanaryPolicy::new(0).unwrap().admits("coupon"));
    assert!(CanaryPolicy::new(101).is_err());
}

#[test]
fn idempotency_rejects_duplicates() {
    let cache = IdempotencyCache::with_defaults();

    assert!(cache.try_acquire("request-1").unwrap());
    assert!(!cache.try_acquire("request-1").unwrap());
    assert!(cache.try_acquire("request-2").unwrap());
    assert!(cache.try_acquire("").is_err());
}

#[test]
fn trust_store_verifies_fingerprints() {
    let store = TrustStore::new();

    store.trust("coupon", 42).unwrap();

    assert!(store.is_trusted("coupon", 42));
    assert!(!store.is_trusted("coupon", 43));
    assert!(!store.is_trusted("order", 42));
    assert!(store.verify("coupon", 42).is_ok());
    assert!(store.verify("coupon", 43).is_err());
    assert!(store.trust("", 1).is_err());
}

#[test]
fn quota_tracker_exhausts_calls() {
    let tracker = QuotaTracker::new(PluginQuota::new(2, 1).unwrap());
    let plugin = PluginId::from("coupon");

    assert!(tracker.check(&plugin).is_ok());

    tracker.record_call(&plugin);
    tracker.record_call(&plugin);

    assert!(tracker.check(&plugin).is_err());
    assert!(tracker.is_exhausted(&plugin));
}

#[test]
fn token_bucket_limits_burst() {
    let bucket = TokenBucket::new(RateLimit::new(2, 1).unwrap());

    assert!(bucket.try_acquire());
    assert!(bucket.try_acquire());
    assert!(!bucket.try_acquire());
}

#[test]
fn retry_policy_backs_off() {
    let policy = RetryPolicy::default();

    let first = policy.delay_for(1).unwrap();
    let second = policy.delay_for(2).unwrap();

    assert!(second >= first);
    assert!(policy.attempts_exhausted(3));
    assert!(!policy.attempts_exhausted(1));
}

#[test]
fn retry_queue_schedules_entries() {
    let queue = RetryQueue::new(RetryQueueConfig::default()).unwrap();

    let delay = queue.schedule("job-1", Some("boom".to_string())).unwrap();

    assert!(delay.is_some());
    assert_eq!(queue.pending(), 1);
    assert!(queue.complete("job-1"));
    assert_eq!(queue.pending(), 0);
}

#[test]
fn plugin_locks_serialize_per_plugin() {
    let locks = PluginLocks::new();
    let plugin = PluginId::from("coupon");

    let value = locks.with_write(&plugin, || 7).unwrap();
    assert_eq!(value, 7);

    let read = locks.with_read(&plugin, || "ok").unwrap();
    assert_eq!(read, "ok");
}

#[test]
fn redaction_hides_long_values() {
    let policy = RedactionPolicy::default();
    let secret = "0123456789abcdef".repeat(20);
    let preview = policy.preview(&secret);

    assert!(preview.len() < secret.len());
    assert!(secret.starts_with(&preview[..4]));
}

#[test]
fn text_table_renders_rows() {
    let mut table = TextTable::new(vec!["plugin".to_string(), "calls".to_string()]).unwrap();

    table.push_row(vec!["coupon".to_string(), "3".to_string()]).unwrap();

    let text = table.to_text();

    assert!(text.contains("plugin"));
    assert!(text.contains("coupon"));
    assert!(text.contains('3'));
    assert!(table.push_row(vec!["only-one".to_string()]).is_err());
}

#[test]
fn text_util_formats_values() {
    assert_eq!(truncate_chars("abcdef", 3), "abc");
    assert_eq!(truncate_chars("ab", 3), "ab");
    assert!(bytes_text(1536).contains("KiB"));
    assert!(percent_text(50.0).contains("50"));
}

#[test]
fn clock_round_trips_rfc3339() {
    let now = SystemTime::now();
    let text = rfc3339(now);

    assert!(text.ends_with('Z'));
    assert!(parse_rfc3339(&text).is_ok());
    assert!(!duration_text(Duration::from_millis(1500)).is_empty());
    assert!(parse_rfc3339("not-a-time").is_err());
}
