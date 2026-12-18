use hot_engine::{
    validate_capability_plugin_id, validate_function_name, CapabilityRegistry, CapabilitySet,
    CAPABILITY_HEADER, MAX_CAPABILITY_FUNCTION_LEN, MAX_CAPABILITY_PLUGIN_ID_LEN, WILDCARD,
};
use hot_engine_api::PluginId;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

// --------------------------------------------------
// 能力清单
// --------------------------------------------------

#[test]
fn test_new_set_denies_everything() {
    let set = CapabilitySet::new("a").unwrap();

    assert!(set.is_empty());
    assert!(!set.permits("run"));
    assert!(set.require("run").is_err());
}

#[test]
fn test_allow_permits_only_declared_function() {
    let set = CapabilitySet::new("a").unwrap().allow("run").unwrap();

    assert!(set.permits("run"));
    assert!(!set.permits("delete_all"));
    assert!(set.require("run").is_ok());
    assert!(set.require("delete_all").is_err());
}

#[test]
fn test_allow_many_registers_all() {
    let set = CapabilitySet::new("a")
        .unwrap()
        .allow_many(["run", "ping", "status"])
        .unwrap();

    assert_eq!(set.len(), 3);
    assert!(set.permits("ping"));
    assert!(set.permits("status"));
}

#[test]
fn test_wildcard_allows_everything() {
    let set = CapabilitySet::new("a").unwrap().allow(WILDCARD).unwrap();

    assert!(set.is_allow_all());
    assert!(set.permits("anything"));
    assert!(set.permits("another"));
}

#[test]
fn test_allow_all_constructor() {
    let set = CapabilitySet::allow_all("a").unwrap();

    assert!(set.is_allow_all());
    assert!(set.permits("whatever"));
}

#[test]
fn test_revoke_removes_permission() {
    let mut set = CapabilitySet::new("a").unwrap().allow("run").unwrap();

    assert!(set.revoke("run"));
    assert!(!set.revoke("run"));
    assert!(!set.permits("run"));
}

#[test]
fn test_functions_are_sorted() {
    let set = CapabilitySet::new("a")
        .unwrap()
        .allow_many(["zeta", "alpha", "mid"])
        .unwrap();

    assert_eq!(set.functions(), vec!["alpha", "mid", "zeta"]);
}

#[test]
fn test_empty_plugin_id_is_rejected() {
    assert!(CapabilitySet::new("").is_err());
    assert!(CapabilitySet::new("   ").is_err());
}

#[test]
fn test_overlong_plugin_id_is_rejected() {
    let long = "a".repeat(MAX_CAPABILITY_PLUGIN_ID_LEN + 1);

    assert!(CapabilitySet::new(long).is_err());
}

#[test]
fn test_empty_function_name_is_rejected() {
    assert!(CapabilitySet::new("a").unwrap().allow("").is_err());
    assert!(CapabilitySet::new("a").unwrap().allow("  ").is_err());
}

#[test]
fn test_overlong_function_name_is_rejected() {
    let long = "f".repeat(MAX_CAPABILITY_FUNCTION_LEN + 1);

    assert!(CapabilitySet::new("a").unwrap().allow(long).is_err());
}

#[test]
fn test_multiline_function_name_is_rejected() {
    assert!(CapabilitySet::new("a").unwrap().allow("run\nother").is_err());
}

// --------------------------------------------------
// 注册表
// --------------------------------------------------

#[test]
fn test_default_registry_denies_unknown_plugin() {
    let registry = CapabilityRegistry::new();

    assert!(registry.is_default_deny());
    assert!(registry.check(&plugin("a"), "run").is_err());
    assert!(!registry.permits(&plugin("a"), "run"));
}

#[test]
fn test_permissive_registry_allows_unknown_plugin() {
    let registry = CapabilityRegistry::permissive();

    assert!(!registry.is_default_deny());
    assert!(registry.check(&plugin("a"), "run").is_ok());
}

#[test]
fn test_registered_plugin_is_checked_even_in_permissive_mode() {
    let registry = CapabilityRegistry::permissive();

    registry.register(CapabilitySet::new("a").unwrap().allow("run").unwrap());

    assert!(registry.check(&plugin("a"), "run").is_ok());
    assert!(registry.check(&plugin("a"), "other").is_err());
}

#[test]
fn test_register_and_get() {
    let registry = CapabilityRegistry::new();

    registry.register(CapabilitySet::new("a").unwrap().allow("run").unwrap());

    let set = registry.get("a").unwrap();

    assert!(set.permits("run"));
    assert_eq!(registry.tracked_plugins(), 1);
    assert_eq!(registry.plugin_ids(), vec!["a"]);
}

#[test]
fn test_unregister_removes_plugin() {
    let registry = CapabilityRegistry::new();

    registry.register(CapabilitySet::new("a").unwrap());

    assert!(registry.unregister("a"));
    assert!(!registry.unregister("a"));
    assert_eq!(registry.tracked_plugins(), 0);
}

#[test]
fn test_register_replaces_existing() {
    let registry = CapabilityRegistry::new();

    registry.register(CapabilitySet::new("a").unwrap().allow("run").unwrap());
    registry.register(CapabilitySet::new("a").unwrap().allow("ping").unwrap());

    assert!(!registry.permits(&plugin("a"), "run"));
    assert!(registry.permits(&plugin("a"), "ping"));
}

#[test]
fn test_clear_removes_all() {
    let registry = CapabilityRegistry::new();

    registry.register(CapabilitySet::new("a").unwrap());
    registry.register(CapabilitySet::new("b").unwrap());
    registry.clear();

    assert_eq!(registry.tracked_plugins(), 0);
}

// --------------------------------------------------
// 文本序列化
// --------------------------------------------------

#[test]
fn test_text_starts_with_header() {
    let registry = CapabilityRegistry::new();

    assert!(registry.to_text().starts_with(CAPABILITY_HEADER));
}

#[test]
fn test_round_trip_through_text() {
    let registry = CapabilityRegistry::new();

    registry.register(
        CapabilitySet::new("coupon")
            .unwrap()
            .allow_many(["run", "ping"])
            .unwrap(),
    );

    let parsed = CapabilityRegistry::parse(&registry.to_text()).unwrap();

    assert!(parsed.permits(&plugin("coupon"), "run"));
    assert!(parsed.permits(&plugin("coupon"), "ping"));
    assert!(!parsed.permits(&plugin("coupon"), "other"));
}

#[test]
fn test_wildcard_round_trip() {
    let registry = CapabilityRegistry::new();

    registry.register(CapabilitySet::allow_all("a").unwrap());

    let parsed = CapabilityRegistry::parse(&registry.to_text()).unwrap();

    assert!(parsed.permits(&plugin("a"), "anything"));
}

#[test]
fn test_permissive_mode_round_trip() {
    let registry = CapabilityRegistry::permissive();

    let parsed = CapabilityRegistry::parse(&registry.to_text()).unwrap();

    assert!(!parsed.is_default_deny());
}

#[test]
fn test_unknown_key_is_rejected() {
    let text = format!("{CAPABILITY_HEADER}\n\n[plugin.a]\nbogus = 1\n");

    assert!(CapabilityRegistry::parse(&text).is_err());
}

#[test]
fn test_invalid_section_is_rejected() {
    let text = format!("{CAPABILITY_HEADER}\n\n[wrong.a]\nallow = run\n");

    assert!(CapabilityRegistry::parse(&text).is_err());
}

#[test]
fn test_allow_outside_section_is_rejected() {
    let text = format!("{CAPABILITY_HEADER}\nallow = run\n");

    assert!(CapabilityRegistry::parse(&text).is_err());
}

#[test]
fn test_invalid_default_is_rejected() {
    let text = format!("{CAPABILITY_HEADER}\ndefault = maybe\n");

    assert!(CapabilityRegistry::parse(&text).is_err());
}

#[test]
fn test_comments_are_ignored() {
    let text = format!("{CAPABILITY_HEADER}\n\n# note\n\n[plugin.a]\nallow = run\n");

    let parsed = CapabilityRegistry::parse(&text).unwrap();

    assert!(parsed.permits(&plugin("a"), "run"));
}

// --------------------------------------------------
// 校验函数
// --------------------------------------------------

#[test]
fn test_validate_plugin_id() {
    assert!(validate_capability_plugin_id("coupon").is_ok());
    assert!(validate_capability_plugin_id("").is_err());
    assert!(validate_capability_plugin_id("a\nb").is_err());
}

#[test]
fn test_validate_function_name() {
    assert!(validate_function_name("run").is_ok());
    assert!(validate_function_name("").is_err());
    assert!(validate_function_name("a\rb").is_err());
}
