use hot_engine_api::{HealthCheckSpec, PluginSpec};

/// 健康检查请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthCheckRequest {
    /// 健康检查函数名。
    pub function: String,

    /// 输入字节。
    pub input: Vec<u8>,

    /// 期望输出（UTF-8，忽略首尾空白）。
    pub expected: Option<String>,
}

impl HealthCheckRequest {
    /// 创建健康检查请求。
    pub fn new(function: impl Into<String>, input: impl Into<Vec<u8>>) -> Self {
        Self {
            function: function.into(),
            input: input.into(),
            expected: None,
        }
    }

    /// 指定期望输出。
    pub fn with_expected(mut self, expected: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self
    }

    /// 根据插件声明构建健康检查请求。
    pub fn from_spec(spec: &PluginSpec, default: &HealthCheckSpec) -> Self {
        let resolved = spec.resolved_health_check(default);

        // 先取输入，再把其余字段移出结构体。
        let input = resolved.input_bytes();

        Self {
            function: resolved.function,
            input,
            expected: resolved.expected,
        }
    }
}

/// 业务描述探测配置。
///
/// 加载候选 Generation 后，按顺序调用候选函数，
/// 第一个返回非空 UTF-8 文本的函数即为业务描述函数。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BusinessProbe {
    candidates: Vec<String>,
}

impl BusinessProbe {
    /// 禁用业务探测。
    pub fn disabled() -> Self {
        Self::default()
    }

    /// 使用给定的函数名顺序探测。
    pub fn new(candidates: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            candidates: candidates
                .into_iter()
                .map(Into::into)
                .filter(|candidate: &String| !candidate.trim().is_empty())
                .collect(),
        }
    }

    /// 根据插件声明构建探测配置。
    pub fn for_spec(spec: &PluginSpec) -> Self {
        Self::new(spec.business_function_candidates())
    }

    /// 候选函数名。
    pub fn candidates(&self) -> &[String] {
        &self.candidates
    }

    /// 是否禁用探测。
    pub fn is_disabled(&self) -> bool {
        self.candidates.is_empty()
    }
}
