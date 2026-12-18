use std::sync::Arc;

use hot_engine::{ConcurrencyRegistry, DEFAULT_MAX_CONCURRENCY};
use hot_engine_api::PluginId;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

// --------------------------------------------------
// 默认值
// --------------------------------------------------

#[test]
fn test_default_limit() {
    let registry = ConcurrencyRegistry::new();

    assert_eq!(registry.default_limit(), DEFAULT_MAX_CONCURRENCY);
    assert_eq!(registry.limit(&plugin("a")), DEFAULT_MAX_CONCURRENCY);
}

#[test]
fn test_zero_default_limit_is_clamped_to_one() {
    let registry = ConcurrencyRegistry::with_default_limit(0);

    assert_eq!(registry.default_limit(), 1);
}

// --------------------------------------------------
// 名额占用
// --------------------------------------------------

#[test]
fn test_acquire_within_limit_succeeds() {
    let registry = Arc::new(ConcurrencyRegistry::with_default_limit(2));
    let id = plugin("a");

    let first = registry.try_acquire(&id).unwrap();
    let second = registry.try_acquire(&id).unwrap();

    assert_eq!(registry.in_flight(&id), 2);
    assert_eq!(first.plugin_id(), &id);
    assert_eq!(second.plugin_id(), &id);
}

#[test]
fn test_acquire_over_limit_fails_immediately() {
    let registry = Arc::new(ConcurrencyRegistry::with_default_limit(1));
    let id = plugin("a");

    let _permit = registry.try_acquire(&id).unwrap();

    let error = match registry.try_acquire(&id) {
        Ok(_) => panic!("second acquire must fail"),
        Err(error) => error,
    };

    assert!(
        error.to_string().contains("concurrency limit"),
        "error must explain the limit, got: {error}"
    );

    assert_eq!(registry.in_flight(&id), 1);
}

#[test]
fn test_permit_release_frees_the_slot() {
    let registry = Arc::new(ConcurrencyRegistry::with_default_limit(1));
    let id = plugin("a");

    {
        let _permit = registry.try_acquire(&id).unwrap();
        assert_eq!(registry.in_flight(&id), 1);
    }

    assert_eq!(registry.in_flight(&id), 0);

    assert!(
        registry.try_acquire(&id).is_ok(),
        "released slot must be reusable"
    );
}

#[test]
fn test_plugins_are_isolated() {
    let registry = Arc::new(ConcurrencyRegistry::with_default_limit(1));

    let _a = registry.try_acquire(&plugin("a")).unwrap();

    assert!(
        registry.try_acquire(&plugin("b")).is_ok(),
        "one plugin's limit must not block another"
    );
}

// --------------------------------------------------
// 插件级覆盖
// --------------------------------------------------

#[test]
fn test_plugin_limit_override() {
    let registry = Arc::new(ConcurrencyRegistry::with_default_limit(4));
    let id = plugin("a");

    registry.set_limit(&id, 1).unwrap();

    assert_eq!(registry.limit(&id), 1);

    let _permit = registry.try_acquire(&id).unwrap();

    assert!(registry.try_acquire(&id).is_err());
}

#[test]
fn test_zero_plugin_limit_is_rejected() {
    let registry = ConcurrencyRegistry::new();

    assert!(registry.set_limit(&plugin("a"), 0).is_err());
}

#[test]
fn test_clear_limit_restores_default() {
    let registry = ConcurrencyRegistry::with_default_limit(4);
    let id = plugin("a");

    registry.set_limit(&id, 1).unwrap();

    assert!(registry.clear_limit(&id));

    assert_eq!(registry.limit(&id), 4);

    assert!(!registry.clear_limit(&id), "second clear must report absence");
}

// --------------------------------------------------
// 观测
// --------------------------------------------------

#[test]
fn test_tracked_plugins_counts_registered_slots() {
    let registry = Arc::new(ConcurrencyRegistry::new());

    assert_eq!(registry.tracked_plugins(), 0);

    let _a = registry.try_acquire(&plugin("a")).unwrap();
    let _b = registry.try_acquire(&plugin("b")).unwrap();

    assert_eq!(registry.tracked_plugins(), 2);
}

#[test]
fn test_to_text_lists_limits_and_in_flight() {
    let registry = Arc::new(ConcurrencyRegistry::with_default_limit(2));
    let id = plugin("a");

    let _permit = registry.try_acquire(&id).unwrap();

    let text = registry.to_text();

    assert!(text.contains("default concurrency limit: 2"));
    assert!(text.contains("a: limit = 2, in flight = 1"));
}

#[test]
fn test_in_flight_of_unknown_plugin_is_zero() {
    let registry = ConcurrencyRegistry::new();

    assert_eq!(registry.in_flight(&plugin("missing")), 0);
}
