//! 插件依赖拓扑：加载前先确认依赖已就绪，卸载前先确认没有别人依赖它。
//!
//! 插件之间常有依赖关系（A 调用 B 的导出）。没有拓扑约束时，
//! 卸载 B 会让 A 在运行期才炸，热更新 B 也可能让 A 拿到不兼容的版本。
//! 本模块维护有向依赖图，提供加载顺序、循环检测与安全卸载判定。

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::RwLock;

use hot_engine_api::{HotEngineError, PluginId, Result};

/// 单个插件最多声明的依赖数。
pub const MAX_DEPENDENCIES: usize = 64;

/// 依赖图。
pub struct DependencyGraph {
    edges: RwLock<BTreeMap<String, BTreeSet<String>>>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self {
            edges: RwLock::new(BTreeMap::new()),
        }
    }

    /// 声明 `plugin_id` 依赖 `dependency`。
    ///
    /// 自依赖与直接形成的环会被拒绝。
    pub fn add_dependency(&self, plugin_id: &PluginId, dependency: &PluginId) -> Result<()> {
        let from = plugin_id.as_str();
        let to = dependency.as_str();

        if from == to {
            return Err(HotEngineError::Configuration(format!(
                "plugin '{from}' cannot depend on itself"
            )));
        }

        let mut edges = self
            .edges
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let existing = edges.entry(from.to_string()).or_default();

        if existing.len() >= MAX_DEPENDENCIES {
            return Err(HotEngineError::Configuration(format!(
                "plugin '{from}' exceeds {MAX_DEPENDENCIES} dependencies"
            )));
        }

        existing.insert(to.to_string());
        edges.entry(to.to_string()).or_default();

        if has_cycle(&edges, from) {
            let existing = edges.get_mut(from).expect("entry exists");
            existing.remove(to);

            return Err(HotEngineError::Configuration(format!(
                "dependency '{from}' -> '{to}' would create a cycle"
            )));
        }

        Ok(())
    }

    /// 批量声明依赖。
    pub fn add_dependencies<I>(&self, plugin_id: &PluginId, dependencies: I) -> Result<()>
    where
        I: IntoIterator<Item = PluginId>,
    {
        for dependency in dependencies {
            self.add_dependency(plugin_id, &dependency)?;
        }

        Ok(())
    }

    /// 移除一条依赖。
    pub fn remove_dependency(&self, plugin_id: &PluginId, dependency: &PluginId) -> bool {
        let mut edges = self
            .edges
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        edges
            .get_mut(plugin_id.as_str())
            .map(|set| set.remove(dependency.as_str()))
            .unwrap_or(false)
    }

    /// 移除插件及其全部出边。
    pub fn remove_plugin(&self, plugin_id: &PluginId) -> bool {
        let mut edges = self
            .edges
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        edges.remove(plugin_id.as_str()).is_some()
    }

    /// 直接依赖。
    pub fn dependencies_of(&self, plugin_id: &PluginId) -> Vec<String> {
        self.edges
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id.as_str())
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// 直接依赖它的插件（反向边）。
    pub fn dependents_of(&self, plugin_id: &PluginId) -> Vec<String> {
        let edges = self
            .edges
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        edges
            .iter()
            .filter(|(_, deps)| deps.contains(plugin_id.as_str()))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// 传递闭包：该插件依赖的全部插件。
    pub fn transitive_dependencies(&self, plugin_id: &PluginId) -> Vec<String> {
        let edges = self
            .edges
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut seen = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();

        if let Some(deps) = edges.get(plugin_id.as_str()) {
            queue.extend(deps.iter().cloned());
        }

        while let Some(current) = queue.pop_front() {
            if !seen.insert(current.clone()) {
                continue;
            }

            if let Some(deps) = edges.get(&current) {
                queue.extend(deps.iter().cloned());
            }
        }

        seen.into_iter().collect()
    }

    /// 拓扑排序：返回一个合法的加载顺序。
    ///
    /// 依赖先于被依赖者出现。图中存在环时返回错误。
    pub fn load_order(&self) -> Result<Vec<String>> {
        let edges = self
            .edges
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();

        for (node, deps) in edges.iter() {
            in_degree.entry(node.clone()).or_insert(0);

            for dep in deps {
                *in_degree.entry(dep.clone()).or_insert(0) += 1;
            }
        }

        let mut ready: Vec<String> = in_degree
            .iter()
            .filter(|(_, degree)| **degree == 0)
            .map(|(node, _)| node.clone())
            .collect();

        ready.sort();

        let mut order = Vec::with_capacity(in_degree.len());

        while let Some(node) = ready.pop() {
            order.push(node.clone());

            if let Some(deps) = edges.get(&node) {
                for dep in deps {
                    if let Some(degree) = in_degree.get_mut(dep) {
                        *degree -= 1;

                        if *degree == 0 {
                            ready.push(dep.clone());
                        }
                    }
                }
            }

            ready.sort();
        }

        if order.len() != in_degree.len() {
            return Err(HotEngineError::Configuration(
                "dependency graph contains a cycle".to_string(),
            ));
        }

        order.reverse();

        Ok(order)
    }

    /// 卸载前检查：仍有插件依赖它时拒绝。
    pub fn ensure_unloadable(&self, plugin_id: &PluginId) -> Result<()> {
        let dependents = self.dependents_of(plugin_id);

        if dependents.is_empty() {
            return Ok(());
        }

        Err(HotEngineError::Configuration(format!(
            "plugin '{}' is still required by: {}",
            plugin_id,
            dependents.join(", ")
        )))
    }

    /// 加载前检查：全部依赖是否都已就绪。
    pub fn ensure_dependencies_ready(
        &self,
        plugin_id: &PluginId,
        loaded: &BTreeSet<String>,
    ) -> Result<()> {
        let missing: Vec<String> = self
            .transitive_dependencies(plugin_id)
            .into_iter()
            .filter(|dep| !loaded.contains(dep))
            .collect();

        if missing.is_empty() {
            return Ok(());
        }

        Err(HotEngineError::Configuration(format!(
            "plugin '{}' has unmet dependencies: {}",
            plugin_id,
            missing.join(", ")
        )))
    }

    pub fn tracked_plugins(&self) -> usize {
        self.edges
            .read()
            .map(|edges| edges.len())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        let mut edges = self
            .edges
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        edges.clear();
    }

    pub fn to_text(&self) -> String {
        let edges = self
            .edges
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if edges.is_empty() {
            return "dependencies: empty".to_string();
        }

        let mut lines = Vec::new();

        for (node, deps) in edges.iter() {
            if deps.is_empty() {
                lines.push(format!("{node}: (none)"));
            } else {
                lines.push(format!(
                    "{node}: {}",
                    deps.iter().cloned().collect::<Vec<String>>().join(", ")
                ));
            }
        }

        lines.join("\n")
    }
}

impl Default for DependencyGraph {
    fn default() -> Self {
        Self::new()
    }
}

fn has_cycle(edges: &BTreeMap<String, BTreeSet<String>>, start: &str) -> bool {
    let mut stack = vec![start.to_string()];
    let mut visited = BTreeSet::new();

    while let Some(node) = stack.pop() {
        if !visited.insert(node.clone()) {
            continue;
        }

        if let Some(deps) = edges.get(&node) {
            for dep in deps {
                if dep == start {
                    return true;
                }

                stack.push(dep.clone());
            }
        }
    }

    false
}
