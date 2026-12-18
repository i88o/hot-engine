use std::collections::BTreeSet;

use hot_engine::{DependencyGraph, MAX_DEPENDENCIES};
use hot_engine_api::PluginId;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

// --------------------------------------------------
// 基础
// --------------------------------------------------

#[test]
fn test_empty_graph() {
    let graph = DependencyGraph::new();

    assert_eq!(graph.tracked_plugins(), 0);
    assert_eq!(graph.to_text(), "dependencies: empty");
    assert!(graph.load_order().unwrap().is_empty());
}

#[test]
fn test_add_dependency_registers_both_nodes() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert_eq!(graph.tracked_plugins(), 2);
    assert_eq!(graph.dependencies_of(&plugin("a")), vec!["b"]);
    assert!(graph.dependencies_of(&plugin("b")).is_empty());
}

#[test]
fn test_self_dependency_is_rejected() {
    let graph = DependencyGraph::new();

    assert!(graph.add_dependency(&plugin("a"), &plugin("a")).is_err());
}

#[test]
fn test_duplicate_dependency_is_idempotent() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert_eq!(graph.dependencies_of(&plugin("a")).len(), 1);
}

#[test]
fn test_dependency_limit_is_enforced() {
    let graph = DependencyGraph::new();

    for index in 0..MAX_DEPENDENCIES {
        graph
            .add_dependency(&plugin("a"), &plugin(&format!("dep{index}")))
            .unwrap();
    }

    assert!(graph
        .add_dependency(&plugin("a"), &plugin("one-too-many"))
        .is_err());
}

// --------------------------------------------------
// 环检测
// --------------------------------------------------

#[test]
fn test_direct_cycle_is_rejected() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert!(graph.add_dependency(&plugin("b"), &plugin("a")).is_err());
}

#[test]
fn test_indirect_cycle_is_rejected() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("b"), &plugin("c")).unwrap();

    assert!(graph.add_dependency(&plugin("c"), &plugin("a")).is_err());
}

#[test]
fn test_rejected_cycle_leaves_graph_unchanged() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    let _ = graph.add_dependency(&plugin("b"), &plugin("a"));

    assert!(graph.dependencies_of(&plugin("b")).is_empty());
}

#[test]
fn test_diamond_is_not_a_cycle() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("a"), &plugin("c")).unwrap();
    graph.add_dependency(&plugin("b"), &plugin("d")).unwrap();
    graph.add_dependency(&plugin("c"), &plugin("d")).unwrap();

    assert!(graph.load_order().is_ok());
}

// --------------------------------------------------
// 反向边与传递闭包
// --------------------------------------------------

#[test]
fn test_dependents_of() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("shared")).unwrap();
    graph.add_dependency(&plugin("b"), &plugin("shared")).unwrap();

    let mut dependents = graph.dependents_of(&plugin("shared"));
    dependents.sort();

    assert_eq!(dependents, vec!["a", "b"]);
}

#[test]
fn test_transitive_dependencies() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("b"), &plugin("c")).unwrap();
    graph.add_dependency(&plugin("c"), &plugin("d")).unwrap();

    assert_eq!(
        graph.transitive_dependencies(&plugin("a")),
        vec!["b", "c", "d"]
    );
}

#[test]
fn test_transitive_dependencies_of_leaf_is_empty() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert!(graph.transitive_dependencies(&plugin("b")).is_empty());
}

// --------------------------------------------------
// 拓扑排序
// --------------------------------------------------

#[test]
fn test_load_order_puts_dependencies_first() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("b"), &plugin("c")).unwrap();

    let order = graph.load_order().unwrap();

    let position = |name: &str| order.iter().position(|item| item == name).unwrap();

    assert!(position("c") < position("b"));
    assert!(position("b") < position("a"));
}

#[test]
fn test_load_order_covers_all_nodes() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("c"), &plugin("d")).unwrap();

    let order = graph.load_order().unwrap();

    assert_eq!(order.len(), 4);
}

// --------------------------------------------------
// 加载与卸载检查
// --------------------------------------------------

#[test]
fn test_unloadable_when_no_dependents() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert!(graph.ensure_unloadable(&plugin("a")).is_ok());
}

#[test]
fn test_unload_rejected_when_dependents_exist() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert!(graph.ensure_unloadable(&plugin("b")).is_err());
}

#[test]
fn test_dependencies_ready_when_all_loaded() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("b"), &plugin("c")).unwrap();

    let mut loaded = BTreeSet::new();
    loaded.insert("b".to_string());
    loaded.insert("c".to_string());

    assert!(graph
        .ensure_dependencies_ready(&plugin("a"), &loaded)
        .is_ok());
}

#[test]
fn test_dependencies_missing_is_rejected() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.add_dependency(&plugin("b"), &plugin("c")).unwrap();

    let mut loaded = BTreeSet::new();
    loaded.insert("b".to_string());

    assert!(graph
        .ensure_dependencies_ready(&plugin("a"), &loaded)
        .is_err());
}

#[test]
fn test_plugin_without_dependencies_is_always_ready() {
    let graph = DependencyGraph::new();

    assert!(graph
        .ensure_dependencies_ready(&plugin("a"), &BTreeSet::new())
        .is_ok());
}

// --------------------------------------------------
// 移除与清理
// --------------------------------------------------

#[test]
fn test_remove_dependency() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert!(graph.remove_dependency(&plugin("a"), &plugin("b")));
    assert!(!graph.remove_dependency(&plugin("a"), &plugin("b")));
    assert!(graph.dependencies_of(&plugin("a")).is_empty());
}

#[test]
fn test_remove_plugin() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    assert!(graph.remove_plugin(&plugin("a")));
    assert!(!graph.remove_plugin(&plugin("a")));
    assert_eq!(graph.tracked_plugins(), 1);
}

#[test]
fn test_clear() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();
    graph.clear();

    assert_eq!(graph.tracked_plugins(), 0);
}

// --------------------------------------------------
// 文本
// --------------------------------------------------

#[test]
fn test_to_text_lists_edges() {
    let graph = DependencyGraph::new();

    graph.add_dependency(&plugin("a"), &plugin("b")).unwrap();

    let text = graph.to_text();

    assert!(text.contains("a: b"));
    assert!(text.contains("b: (none)"));
}

#[test]
fn test_add_dependencies_batch() {
    let graph = DependencyGraph::new();

    graph
        .add_dependencies(&plugin("a"), [plugin("b"), plugin("c")])
        .unwrap();

    assert_eq!(graph.dependencies_of(&plugin("a")).len(), 2);
}
