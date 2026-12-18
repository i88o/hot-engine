use hot_engine::{
    PluginResourceQuota, ResourceQuotaRegistry, DEFAULT_PLUGIN_INSTANCES,
    DEFAULT_PLUGIN_MEMORY_BYTES, DEFAULT_PLUGIN_OUTPUT_BYTES,
};
use hot_engine_api::PluginId;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

// --------------------------------------------------
// 额度
// --------------------------------------------------

#[test]
fn test_default_quota() {
    let quota = PluginResourceQuota::default();

    assert_eq!(quota.memory_bytes(), DEFAULT_PLUGIN_MEMORY_BYTES);
    assert_eq!(quota.instances(), DEFAULT_PLUGIN_INSTANCES);
    assert_eq!(quota.output_bytes(), DEFAULT_PLUGIN_OUTPUT_BYTES);
}

#[test]
fn test_new_with_valid_values() {
    let quota = PluginResourceQuota::new(1024, 2, 512).unwrap();

    assert_eq!(quota.memory_bytes(), 1024);
    assert_eq!(quota.instances(), 2);
    assert_eq!(quota.output_bytes(), 512);
}

#[test]
fn test_zero_memory_is_rejected() {
    assert!(PluginResourceQuota::new(0, 1, 1).is_err());
}

#[test]
fn test_zero_instances_is_rejected() {
    assert!(PluginResourceQuota::new(1, 0, 1).is_err());
}

#[test]
fn test_zero_output_is_rejected() {
    assert!(PluginResourceQuota::new(1, 1, 0).is_err());
}

#[test]
fn test_builder_overrides() {
    let quota = PluginResourceQuota::default()
        .with_memory_bytes(2048)
        .unwrap()
        .with_instances(8)
        .unwrap()
        .with_output_bytes(4096)
        .unwrap();

    assert_eq!(quota.memory_bytes(), 2048);
    assert_eq!(quota.instances(), 8);
    assert_eq!(quota.output_bytes(), 4096);
}

#[test]
fn test_builder_rejects_zero() {
    let quota = PluginResourceQuota::default();

    assert!(quota.with_memory_bytes(0).is_err());
    assert!(quota.with_instances(0).is_err());
    assert!(quota.with_output_bytes(0).is_err());
}

#[test]
fn test_check_output_within_quota() {
    let quota = PluginResourceQuota::new(1024, 1, 100).unwrap();

    assert!(quota.check_output(0).is_ok());
    assert!(quota.check_output(100).is_ok());
}

#[test]
fn test_check_output_over_quota() {
    let quota = PluginResourceQuota::new(1024, 1, 100).unwrap();

    assert!(quota.check_output(101).is_err());
}

#[test]
fn test_to_text_mentions_dimensions() {
    let text = PluginResourceQuota::default().to_text();

    assert!(text.contains("memory="));
    assert!(text.contains("instances="));
    assert!(text.contains("output="));
}

// --------------------------------------------------
// 注册表
// --------------------------------------------------

#[test]
fn test_registry_uses_default_for_unknown_plugin() {
    let registry = ResourceQuotaRegistry::new();

    assert_eq!(
        registry.quota_for(&plugin("a")).memory_bytes(),
        DEFAULT_PLUGIN_MEMORY_BYTES
    );
    assert_eq!(registry.tracked_plugins(), 0);
}

#[test]
fn test_registry_override() {
    let registry = ResourceQuotaRegistry::new();

    registry
        .set(&plugin("a"), PluginResourceQuota::new(1024, 2, 512).unwrap())
        .unwrap();

    assert_eq!(registry.quota_for(&plugin("a")).memory_bytes(), 1024);
    assert_eq!(registry.tracked_plugins(), 1);
}

#[test]
fn test_registry_override_is_isolated_per_plugin() {
    let registry = ResourceQuotaRegistry::new();

    registry
        .set(&plugin("a"), PluginResourceQuota::new(1024, 2, 512).unwrap())
        .unwrap();

    assert_eq!(
        registry.quota_for(&plugin("b")).memory_bytes(),
        DEFAULT_PLUGIN_MEMORY_BYTES
    );
}

#[test]
fn test_registry_remove_restores_default() {
    let registry = ResourceQuotaRegistry::new();

    registry
        .set(&plugin("a"), PluginResourceQuota::new(1024, 2, 512).unwrap())
        .unwrap();

    assert!(registry.remove(&plugin("a")));
    assert!(!registry.remove(&plugin("a")));
    assert_eq!(
        registry.quota_for(&plugin("a")).memory_bytes(),
        DEFAULT_PLUGIN_MEMORY_BYTES
    );
}

#[test]
fn test_registry_custom_default() {
    let registry =
        ResourceQuotaRegistry::with_default(PluginResourceQuota::new(4096, 3, 2048).unwrap());

    assert_eq!(registry.default_quota().memory_bytes(), 4096);
    assert_eq!(registry.quota_for(&plugin("a")).instances(), 3);
}

#[test]
fn test_registry_check_output() {
    let registry = ResourceQuotaRegistry::new();

    registry
        .set(&plugin("a"), PluginResourceQuota::new(1024, 1, 100).unwrap())
        .unwrap();

    assert!(registry.check_output(&plugin("a"), 100).is_ok());
    assert!(registry.check_output(&plugin("a"), 101).is_err());
}

#[test]
fn test_registry_check_memory() {
    let registry = ResourceQuotaRegistry::new();

    registry
        .set(&plugin("a"), PluginResourceQuota::new(1024, 1, 100).unwrap())
        .unwrap();

    assert!(registry.check_memory(&plugin("a"), 1024).is_ok());
    assert!(registry.check_memory(&plugin("a"), 1025).is_err());
}

#[test]
fn test_registry_clear() {
    let registry = ResourceQuotaRegistry::new();

    registry
        .set(&plugin("a"), PluginResourceQuota::new(1024, 1, 100).unwrap())
        .unwrap();
    registry.clear();

    assert_eq!(registry.tracked_plugins(), 0);
}

#[test]
fn test_registry_to_text() {
    let registry = ResourceQuotaRegistry::new();

    registry
        .set(&plugin("a"), PluginResourceQuota::new(1024, 1, 100).unwrap())
        .unwrap();

    let text = registry.to_text();

    assert!(text.contains("default:"));
    assert!(text.contains("a:"));
}
