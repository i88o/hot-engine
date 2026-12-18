//! Validated call request carrying plugin id, function name and input bytes with
//! size limits.

use hot_engine_api::{HotEngineError, PluginId, Result};

pub const MAX_FUNCTION_NAME_LEN: usize = 128;
pub const DEFAULT_MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallLimits {
    max_function_name_len: usize,
    max_input_bytes: usize,
}

impl CallLimits {
    pub fn new(max_function_name_len: usize, max_input_bytes: usize) -> Result<Self> {
        if max_function_name_len == 0 {
            return Err(HotEngineError::Configuration(
                "max_function_name_len must be greater than zero".to_string(),
            ));
        }

        if max_input_bytes == 0 {
            return Err(HotEngineError::Configuration(
                "max_input_bytes must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            max_function_name_len,
            max_input_bytes,
        })
    }

    pub fn max_function_name_len(&self) -> usize {
        self.max_function_name_len
    }

    pub fn max_input_bytes(&self) -> usize {
        self.max_input_bytes
    }

    pub fn validate(&self) -> Result<()> {
        Self::new(self.max_function_name_len, self.max_input_bytes).map(|_| ())
    }
}

impl Default for CallLimits {
    fn default() -> Self {
        Self {
            max_function_name_len: MAX_FUNCTION_NAME_LEN,
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallRequest {
    plugin_id: PluginId,
    function: String,
    input: Vec<u8>,
}

impl CallRequest {
    pub fn new(
        plugin_id: impl Into<PluginId>,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Self> {
        Self::with_limits(plugin_id, function, input, CallLimits::default())
    }

    pub fn with_limits(
        plugin_id: impl Into<PluginId>,
        function: impl Into<String>,
        input: Vec<u8>,
        limits: CallLimits,
    ) -> Result<Self> {
        let plugin_id = plugin_id.into();
        let function = function.into();

        if plugin_id.as_str().trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "plugin id must not be empty".to_string(),
            ));
        }

        let name = function.trim();

        if name.is_empty() {
            return Err(HotEngineError::Configuration(
                "function name must not be empty".to_string(),
            ));
        }

        if name.chars().count() > limits.max_function_name_len() {
            return Err(HotEngineError::Configuration(format!(
                "function name exceeds {} characters",
                limits.max_function_name_len()
            )));
        }

        if name.chars().any(char::is_control) {
            return Err(HotEngineError::Configuration(
                "function name must not contain control characters".to_string(),
            ));
        }

        if input.len() > limits.max_input_bytes() {
            return Err(HotEngineError::Configuration(format!(
                "call input exceeds {} bytes ({} bytes)",
                limits.max_input_bytes(),
                input.len()
            )));
        }

        Ok(Self {
            plugin_id,
            function,
            input,
        })
    }

    pub fn plugin_id(&self) -> &PluginId {
        &self.plugin_id
    }

    pub fn function(&self) -> &str {
        &self.function
    }

    pub fn input(&self) -> &[u8] {
        &self.input
    }

    pub fn input_len(&self) -> usize {
        self.input.len()
    }

    pub fn is_empty_input(&self) -> bool {
        self.input.is_empty()
    }

    pub fn into_parts(self) -> (PluginId, String, Vec<u8>) {
        (self.plugin_id, self.function, self.input)
    }
}
