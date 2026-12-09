use extism::Plugin;

use hot_engine_core::{
    PluginWorker,
    RuntimeError,
};

pub(crate) struct ExtismPluginWorker {
    plugin: Plugin,
}

impl ExtismPluginWorker {
    pub(crate) fn new(plugin: Plugin) -> Self {
        Self {
            plugin,
        }
    }
}

impl PluginWorker for ExtismPluginWorker {
    fn call(
        &mut self,
        function: &str,
        input: &[u8],
    ) -> Result<Vec<u8>, RuntimeError> {
        let output: Result<Vec<u8>, extism::Error> =
            self.plugin.call(function, input);

        output.map_err(|error| {
            RuntimeError::new(format!(
                "Extism function '{}' failed: {}",
                function,
                error
            ))
        })
    }
}