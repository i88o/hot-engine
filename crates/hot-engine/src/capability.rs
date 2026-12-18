//! 插件权限与能力声明：把"插件能做什么"从隐式约定变成显式白名单。
//!
//! WASM 沙箱能挡住内存越界，挡不住"这个插件本来就不该被允许调用某个导出函数"。
//! 本模块为每个插件维护一份能力清单，调用前先做授权判定，
//! 未声明的函数一律拒绝，避免插件被替换后悄悄扩大攻击面。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::RwLock;

use hot_engine_api::{HotEngineError, PluginId, Result};

/// 能力清单文本头。
pub const CAPABILITY_HEADER: &str = "# hot-engine capabilities v1";

/// 插件标识最大长度。
pub const MAX_CAPABILITY_PLUGIN_ID_LEN: usize = 128;

/// 单个函数名最大长度。
pub const MAX_CAPABILITY_FUNCTION_LEN: usize = 128;

/// 通配符：允许该插件调用任意导出函数。
pub const WILDCARD: &str = "*";

/// 单个插件的能力清单。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilitySet {
    plugin_id: String,
    functions: BTreeSet<String>,
    allow_all: bool,
}

impl CapabilitySet {
    /// 创建一份空清单：默认拒绝一切调用。
    pub fn new(plugin_id: impl Into<String>) -> Result<Self> {
        let plugin_id = plugin_id.into();

        validate_plugin_id(&plugin_id)?;

        Ok(Self {
            plugin_id,
            functions: BTreeSet::new(),
            allow_all: false,
        })
    }

    /// 允许调用任意导出函数。
    pub fn allow_all(plugin_id: impl Into<String>) -> Result<Self> {
        let mut set = Self::new(plugin_id)?;
        set.allow_all = true;

        Ok(set)
    }

    /// 追加一个允许调用的函数。
    pub fn allow(mut self, function: impl Into<String>) -> Result<Self> {
        let function = function.into();

        validate_function_name(&function)?;

        if function == WILDCARD {
            self.allow_all = true;
        } else {
            self.functions.insert(function);
        }

        Ok(self)
    }

    /// 批量追加允许调用的函数。
    pub fn allow_many<I, S>(mut self, functions: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        for function in functions {
            self = self.allow(function)?;
        }

        Ok(self)
    }

    /// 撤销一个函数的授权。
    pub fn revoke(&mut self, function: &str) -> bool {
        self.functions.remove(function)
    }

    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    pub fn is_allow_all(&self) -> bool {
        self.allow_all
    }

    pub fn functions(&self) -> Vec<String> {
        self.functions.iter().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.functions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.functions.is_empty() && !self.allow_all
    }

    /// 是否允许调用指定函数。
    pub fn permits(&self, function: &str) -> bool {
        self.allow_all || self.functions.contains(function)
    }

    /// 授权判定，未授权时返回错误。
    pub fn require(&self, function: &str) -> Result<()> {
        if self.permits(function) {
            return Ok(());
        }

        Err(HotEngineError::Configuration(format!(
            "plugin '{}' is not allowed to call '{}'",
            self.plugin_id, function
        )))
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();

        out.push_str(&format!("[plugin.{}]\n", self.plugin_id));

        if self.allow_all {
            out.push_str(&format!("allow = {WILDCARD}\n"));
        } else {
            for function in &self.functions {
                out.push_str(&format!("allow = {function}\n"));
            }
        }

        out
    }
}

/// 全部插件的能力清单表。
pub struct CapabilityRegistry {
    default_deny: bool,
    sets: RwLock<BTreeMap<String, CapabilitySet>>,
}

impl CapabilityRegistry {
    /// 默认拒绝：未登记的插件一律不可调用。
    pub fn new() -> Self {
        Self {
            default_deny: true,
            sets: RwLock::new(BTreeMap::new()),
        }
    }

    /// 默认放行：未登记的插件不受限制，仅对已登记插件做白名单校验。
    pub fn permissive() -> Self {
        Self {
            default_deny: false,
            sets: RwLock::new(BTreeMap::new()),
        }
    }

    pub fn is_default_deny(&self) -> bool {
        self.default_deny
    }

    /// 登记或替换一份能力清单。
    pub fn register(&self, set: CapabilitySet) {
        let mut sets = self
            .sets
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        sets.insert(set.plugin_id.clone(), set);
    }

    /// 注销插件的能力清单。
    pub fn unregister(&self, plugin_id: &str) -> bool {
        let mut sets = self
            .sets
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        sets.remove(plugin_id).is_some()
    }

    pub fn get(&self, plugin_id: &str) -> Option<CapabilitySet> {
        self.sets
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .cloned()
    }

    /// 授权判定。
    pub fn check(&self, plugin_id: &PluginId, function: &str) -> Result<()> {
        let sets = self
            .sets
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        match sets.get(plugin_id.as_str()) {
            Some(set) => set.require(function),
            None if self.default_deny => Err(HotEngineError::Configuration(format!(
                "plugin '{}' has no capability declaration",
                plugin_id
            ))),
            None => Ok(()),
        }
    }

    pub fn permits(&self, plugin_id: &PluginId, function: &str) -> bool {
        self.check(plugin_id, function).is_ok()
    }

    pub fn tracked_plugins(&self) -> usize {
        self.sets
            .read()
            .map(|sets| sets.len())
            .unwrap_or_default()
    }

    pub fn plugin_ids(&self) -> Vec<String> {
        self.sets
            .read()
            .map(|sets| sets.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        let mut sets = self
            .sets
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        sets.clear();
    }

    pub fn to_text(&self) -> String {
        let sets = self
            .sets
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut out = String::new();

        out.push_str(CAPABILITY_HEADER);
        out.push('\n');
        out.push_str(&format!(
            "default = {}\n",
            if self.default_deny { "deny" } else { "allow" }
        ));

        for set in sets.values() {
            out.push('\n');
            out.push_str(&set.to_text());
        }

        out
    }

    /// 解析能力清单文本。
    pub fn parse(text: &str) -> Result<Self> {
        let mut registry = Self::new();
        let mut current: Option<CapabilitySet> = None;

        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if line.starts_with('[') && line.ends_with(']') {
                if let Some(set) = current.take() {
                    registry.register(set);
                }

                let name = &line[1..line.len() - 1];
                let plugin_id = name.strip_prefix("plugin.").ok_or_else(|| {
                    HotEngineError::Configuration(format!(
                        "invalid capability section on line {}: {name}",
                        index + 1
                    ))
                })?;

                current = Some(CapabilitySet::new(plugin_id)?);

                continue;
            }

            let (key, value) = line.split_once('=').ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "invalid capability line {}: {line}",
                    index + 1
                ))
            })?;

            let key = key.trim();
            let value = value.trim();

            match key {
                "default" => {
                    registry.default_deny = match value {
                        "deny" => true,
                        "allow" => false,
                        other => {
                            return Err(HotEngineError::Configuration(format!(
                                "invalid capability default on line {}: {other}",
                                index + 1
                            )));
                        }
                    };
                }
                "allow" => {
                    let set = current.take().ok_or_else(|| {
                        HotEngineError::Configuration(format!(
                            "capability allow outside section on line {}",
                            index + 1
                        ))
                    })?;

                    current = Some(set.allow(value)?);
                }
                other => {
                    return Err(HotEngineError::Configuration(format!(
                        "unknown capability key on line {}: {other}",
                        index + 1
                    )));
                }
            }
        }

        if let Some(set) = current.take() {
            registry.register(set);
        }

        Ok(registry)
    }
}

impl Default for CapabilityRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// 校验插件标识。
pub fn validate_plugin_id(plugin_id: &str) -> Result<()> {
    if plugin_id.trim().is_empty() {
        return Err(HotEngineError::Configuration(
            "capability plugin id must not be empty".to_string(),
        ));
    }

    if plugin_id.len() > MAX_CAPABILITY_PLUGIN_ID_LEN {
        return Err(HotEngineError::Configuration(format!(
            "capability plugin id must not exceed {MAX_CAPABILITY_PLUGIN_ID_LEN} bytes"
        )));
    }

    if plugin_id.contains('\n') || plugin_id.contains('\r') {
        return Err(HotEngineError::Configuration(
            "capability plugin id must be single line".to_string(),
        ));
    }

    Ok(())
}

/// 校验函数名。
pub fn validate_function_name(function: &str) -> Result<()> {
    if function.trim().is_empty() {
        return Err(HotEngineError::Configuration(
            "capability function name must not be empty".to_string(),
        ));
    }

    if function.len() > MAX_CAPABILITY_FUNCTION_LEN {
        return Err(HotEngineError::Configuration(format!(
            "capability function name must not exceed {MAX_CAPABILITY_FUNCTION_LEN} bytes"
        )));
    }

    if function.contains('\n') || function.contains('\r') {
        return Err(HotEngineError::Configuration(
            "capability function name must be single line".to_string(),
        ));
    }

    Ok(())
}
