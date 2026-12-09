
#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

use hot_engine_core::{
    Generation,
    GenerationManager,
    GenerationState,
    PluginConfig,
    PluginRuntime,
    PluginWorker,
    RuntimeError,
    WorkerHandle,
    SharedGeneration,
};

    struct MockRuntime;

    struct MockWorker;

    impl PluginRuntime for MockRuntime {
        fn create_worker(
            &self,
            _config: &PluginConfig,
        ) -> Result<Box<dyn PluginWorker>, RuntimeError> {
            Ok(Box::new(MockWorker))
        }
    }

    impl PluginWorker for MockWorker {
        fn call(
            &mut self,
            _function: &str,
            _input: &[u8],
        ) -> Result<Vec<u8>, RuntimeError> {
            Ok(Vec::new())
        }
    }

    async fn create_generation(name: &str) -> SharedGeneration {
        let runtime = Arc::new(MockRuntime);

        let config = PluginConfig {
            name: name.to_string(),
            wasm_path: PathBuf::from("mock.wasm"),
        };

        let worker = WorkerHandle::spawn(runtime, config)
            .await
            .expect("worker creation should succeed");

        Arc::new(Generation::new(name, worker))
    }

    #[tokio::test]
    async fn test_first_activation() {
        let manager = GenerationManager::new();
        let generation = create_generation("plugin-v1").await;

        let result = manager
            .activate(generation.clone())
            .await;

        assert!(result.is_ok());
        assert!(result.unwrap().is_none());

        assert_eq!(
            generation.state(),
            GenerationState::Active
        );

        let current = manager.current().await.unwrap();

        assert_eq!(current.id(), generation.id());
    }

    #[tokio::test]
    async fn test_generation_replacement() {
        let manager = GenerationManager::new();

        let generation_a = create_generation("plugin-v1").await;
        let generation_b = create_generation("plugin-v2").await;

        manager
            .activate(generation_a.clone())
            .await
            .unwrap();

        let previous = manager
            .activate(generation_b.clone())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(previous.id(), generation_a.id());

        assert_eq!(
            generation_a.state(),
            GenerationState::Retired
        );

        assert_eq!(
            generation_b.state(),
            GenerationState::Active
        );

        let current = manager.current().await.unwrap();

        assert_eq!(current.id(), generation_b.id());
    }

    #[tokio::test]
    async fn test_duplicate_activation_is_rejected() {
        let manager = GenerationManager::new();
        let generation = create_generation("plugin-v1").await;

        manager
            .activate(generation.clone())
            .await
            .unwrap();

        let result = manager
            .activate(generation.clone())
            .await;

        assert!(result.is_err());

        let current = manager.current().await.unwrap();

        assert_eq!(current.id(), generation.id());
        assert_eq!(
            generation.state(),
            GenerationState::Active
        );
    }

    #[tokio::test]
    async fn test_old_generation_remains_alive() {
        let manager = GenerationManager::new();

        let generation_a = create_generation("plugin-v1").await;
        let generation_b = create_generation("plugin-v2").await;

        manager
            .activate(generation_a.clone())
            .await
            .unwrap();

        let old_reference = manager.current().await.unwrap();

        manager
            .activate(generation_b.clone())
            .await
            .unwrap();

        assert_eq!(
            old_reference.state(),
            GenerationState::Retired
        );

        assert_eq!(
            old_reference.id(),
            generation_a.id()
        );

        // 旧 Generation 仍然可以调用 Worker。
        let result = old_reference
            .worker()
            .call("test", Vec::new())
            .await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_clear_generation() {
        let manager = GenerationManager::new();
        let generation = create_generation("plugin-v1").await;

        manager
            .activate(generation.clone())
            .await
            .unwrap();

        let removed = manager.clear().await;

        assert!(removed.is_some());

        assert_eq!(
            generation.state(),
            GenerationState::Retired
        );

        assert!(manager.current().await.is_none());
    }

#[tokio::test]
async fn test_concurrent_activation() {
    let manager = Arc::new(GenerationManager::new());

    let generation_a = create_generation("plugin-v1").await;
    let generation_b = create_generation("plugin-v2").await;

    let (result_a, result_b) = tokio::join!(
        manager.activate(generation_a.clone()),
        manager.activate(generation_b.clone()),
    );

    assert!(result_a.is_ok());
    assert!(result_b.is_ok());

    let current = manager.current().await.unwrap();

    // 最终只能有一个 Active Generation。
    assert_eq!(current.state(), GenerationState::Active);

    let active_count = [
        &generation_a,
        &generation_b,
    ]
    .iter()
    .filter(|generation| {
        generation.state() == GenerationState::Active
    })
    .count();

    assert_eq!(active_count, 1);

    // 当前版本必须是 A 或 B。
    assert!(
        current.id() == generation_a.id()
            || current.id() == generation_b.id()
    );

    // 另一个版本必须已经 Retired。
    let retired_count = [
        &generation_a,
        &generation_b,
    ]
    .iter()
    .filter(|generation| {
        generation.state() == GenerationState::Retired
    })
    .count();

    assert_eq!(retired_count, 1);
}



#[tokio::test]
async fn test_failed_activation_preserves_current() {
    let manager = GenerationManager::new();
    let another_manager = GenerationManager::new();

    let generation_a = create_generation("plugin-v1").await;
    let generation_b = create_generation("plugin-v2").await;

    manager
        .activate(generation_a.clone())
        .await
        .unwrap();

    // 先让 B 进入 Active 状态。
    another_manager
        .activate(generation_b.clone())
        .await
        .unwrap();

    // B 已经不是 Created，不能再次作为候选版本。
    let result = manager
        .activate(generation_b.clone())
        .await;

assert!(
    matches!(
        result,
        Err(GenerationState::Active)
    )
);
    // A 必须保持当前版本。
    let current = manager.current().await.unwrap();

    assert_eq!(current.id(), generation_a.id());

    assert_eq!(
        generation_a.state(),
        GenerationState::Active
    );

    assert_eq!(
        generation_b.state(),
        GenerationState::Active
    );
}

}
