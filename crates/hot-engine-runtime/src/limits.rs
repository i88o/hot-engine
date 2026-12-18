//! 插件资源上限：线性内存、实例数、表元素数与单次输出体积。
//!
//! fuel 只约束指令条数，管不住内存与结构体增长；本模块补齐其余维度，
//! 避免单个异常插件拖垮宿主进程。

use hot_engine_core::RuntimeError;

/// 默认单次调用允许的线性内存上限：64 MiB。
pub const DEFAULT_MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;

/// 默认单次调用允许的实例数上限（内核 + 插件 + 插件内部子实例）。
pub const DEFAULT_INSTANCE_LIMIT: usize = 8;

/// 默认单次调用允许的表元素总数上限。
pub const DEFAULT_TABLE_ELEMENTS_LIMIT: usize = 10_000;

/// 默认单次调用允许的表数量上限。
pub const DEFAULT_TABLE_LIMIT: usize = 8;

/// 默认单次调用允许返回的输出体积上限：16 MiB。
///
/// 插件返回的字节会整体读入宿主内存，无上限时一个插件即可撑爆进程。
pub const DEFAULT_OUTPUT_LIMIT_BYTES: usize = 16 * 1024 * 1024;

/// 一组资源上限。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLimits {
    memory_bytes: usize,
    instances: usize,
    table_elements: usize,
    tables: usize,
    output_bytes: usize,
}

impl ResourceLimits {
    /// 以默认值构造。
    pub fn new() -> Self {
        Self::default()
    }

    /// 覆盖线性内存上限。
    pub fn with_memory_bytes(mut self, bytes: usize) -> Result<Self, RuntimeError> {
        if bytes == 0 {
            return Err(RuntimeError::new(
                "resource limit 'memory_bytes' must be greater than zero",
            ));
        }

        self.memory_bytes = bytes;
        Ok(self)
    }

    /// 覆盖实例数上限。
    pub fn with_instances(mut self, instances: usize) -> Result<Self, RuntimeError> {
        if instances == 0 {
            return Err(RuntimeError::new(
                "resource limit 'instances' must be greater than zero",
            ));
        }

        self.instances = instances;
        Ok(self)
    }

    /// 覆盖表元素总数上限。
    pub fn with_table_elements(mut self, elements: usize) -> Result<Self, RuntimeError> {
        if elements == 0 {
            return Err(RuntimeError::new(
                "resource limit 'table_elements' must be greater than zero",
            ));
        }

        self.table_elements = elements;
        Ok(self)
    }

    /// 覆盖表数量上限。
    pub fn with_tables(mut self, tables: usize) -> Result<Self, RuntimeError> {
        if tables == 0 {
            return Err(RuntimeError::new(
                "resource limit 'tables' must be greater than zero",
            ));
        }

        self.tables = tables;
        Ok(self)
    }

    /// 覆盖单次输出体积上限。
    pub fn with_output_bytes(mut self, bytes: usize) -> Result<Self, RuntimeError> {
        if bytes == 0 {
            return Err(RuntimeError::new(
                "resource limit 'output_bytes' must be greater than zero",
            ));
        }

        self.output_bytes = bytes;
        Ok(self)
    }

    pub fn memory_bytes(&self) -> usize {
        self.memory_bytes
    }

    pub fn instances(&self) -> usize {
        self.instances
    }

    pub fn table_elements(&self) -> usize {
        self.table_elements
    }

    pub fn tables(&self) -> usize {
        self.tables
    }

    pub fn output_bytes(&self) -> usize {
        self.output_bytes
    }

    /// 校验输出长度是否在上限内。
    ///
    /// 必须在按长度分配缓冲区之前调用：先校验再分配，
    /// 否则插件报一个超大长度就能让宿主直接 OOM。
    pub fn check_output_length(&self, length: i64) -> Result<usize, RuntimeError> {
        if length < 0 {
            return Err(RuntimeError::new(format!(
                "plugin reported a negative output length: {length}"
            )));
        }

        let length = length as usize;

        if length > self.output_bytes {
            return Err(RuntimeError::new(format!(
                "plugin output of {length} bytes exceeds the configured limit of {} bytes",
                self.output_bytes
            )));
        }

        Ok(length)
    }

    pub fn to_text(&self) -> String {
        format!(
            "resource limits: memory = {} bytes, instances = {}, table elements = {}, tables = {}, output = {} bytes",
            self.memory_bytes, self.instances, self.table_elements, self.tables, self.output_bytes
        )
    }
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            memory_bytes: DEFAULT_MEMORY_LIMIT_BYTES,
            instances: DEFAULT_INSTANCE_LIMIT,
            table_elements: DEFAULT_TABLE_ELEMENTS_LIMIT,
            tables: DEFAULT_TABLE_LIMIT,
            output_bytes: DEFAULT_OUTPUT_LIMIT_BYTES,
        }
    }
}
