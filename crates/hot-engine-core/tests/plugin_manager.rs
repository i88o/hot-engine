
use std::path::PathBuf;
use std::sync::{Arc, Barrier};

use hot_engine_core::{
    GenerationState,
    PluginConfig,
    PluginManager,
    PluginRuntime,
    PluginWorker,
    RuntimeError,
};

// --------------------------------------------------
// Mock Runtime
// --------------------------------------------------

struct MockRuntime {
    barrier: Option<Arc<Barrier>>,
}

struct MockWorker {
    version: String,
    fail_health_check: bool,
    barrier: Option<Arc<Barrier>>,
}

impl PluginRuntime for MockRuntime {
    fn create_worker(
        &self,
        config: &PluginConfig,
    ) -> Result<Box<dyn PluginWorker>, RuntimeError> {
        let version = config
            .wasm_path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("unknown")
            .to_string();

        let fail_health_check = version == "broken";

        Ok(Box::new(MockWorker {
            version,
            fail_health_check,
            barrier: self.barrier.clone(),
        }))
    }
}

impl PluginWorker for MockWorker {
    fn call(
        &mut self,
        function: &str,
        _input: &[u8],
    ) -> Result<Vec<u8>, RuntimeError> {
        match function {
            "health_check" => {
                if self.fail_health_check {
                    return Err(RuntimeError::new(
                        "mock health check failed",
                    ));
                }

                Ok(b"healthy".to_vec())
            }

            "version" => {
                Ok(self.version.as_bytes().to_vec())
            }

            "slow_version" => {
                if self.version == "v1" {
                    let barrier = self.barrier.as_ref().ok_or_else(|| {
                        RuntimeError::new(
                            "barrier is not configured",
                        )
                    })?;

                    // 通知测试：旧请求已经进入 Worker。
                    barrier.wait();

                    // 等待测试允许旧请求继续执行。
                    barrier.wait();
                }

                Ok(self.version.as_bytes().to_vec())
            }

            _ => Err(RuntimeError::new(format!(
                "unknown function: {}",
                function
            ))),
        }
    }
}

// --------------------------------------------------
// Test Helpers
// --------------------------------------------------

fn create_manager() -> PluginManager {
    PluginManager::new(Arc::new(MockRuntime {
        barrier: None,
    }))
}

fn create_config(version: &str) -> PluginConfig {
    PluginConfig {
        name: "test-plugin".to_string(),
        wasm_path: PathBuf::from(format!("{}.wasm", version)),
    }
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

#[tokio::test]
async fn test_successful_plugin_reload() {
    let manager = create_manager();

    // 加载初始版本。
    let old_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    let old_id = old_generation.id();

    assert_eq!(
        old_generation.state(),
        GenerationState::Active
    );

    assert_eq!(
        manager.call("version", vec![]).await.unwrap(),
        b"v1".to_vec()
    );

    // 加载新版本，并执行健康检查。
    let new_generation = manager
        .reload_plugin(
            create_config("v2"),
            "health_check",
            vec![],
        )
        .await
        .unwrap();

    assert_ne!(new_generation.id(), old_id);

    // 新版本成为 Active。
    assert_eq!(
        new_generation.state(),
        GenerationState::Active
    );

    // 旧版本进入 Retired。
    assert_eq!(
        old_generation.state(),
        GenerationState::Retired
    );

    // 新请求使用新版本。
    assert_eq!(
        manager.call("version", vec![]).await.unwrap(),
        b"v2".to_vec()
    );

    // 旧版本仍然可以被已有引用使用。
    assert_eq!(
        old_generation
            .worker()
            .call("version", vec![])
            .await
            .unwrap(),
        b"v1".to_vec()
    );
}

#[tokio::test]
async fn test_failed_health_check_preserves_old_generation() {
    let manager = create_manager();

    // 加载初始版本。
    let old_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    let old_id = old_generation.id();

    // broken 版本的健康检查会失败。
    let result = manager
        .reload_plugin(
            create_config("broken"),
            "health_check",
            vec![],
        )
        .await;

    assert!(result.is_err());

    // 当前版本仍然是旧版本。
    let current = manager.current().await.unwrap();

    assert_eq!(current.id(), old_id);

    assert_eq!(
        current.state(),
        GenerationState::Active
    );

    // 插件调用仍然使用旧版本。
    assert_eq!(
        manager.call("version", vec![]).await.unwrap(),
        b"v1".to_vec()
    );
}

#[tokio::test]
async fn test_old_generation_remains_callable_after_reload() {
    let manager = create_manager();

    let old_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    let new_generation = manager
        .reload_plugin(
            create_config("v2"),
            "health_check",
            vec![],
        )
        .await
        .unwrap();

    // 旧 Generation 已经退役，但仍然被 Arc 持有。
    assert_eq!(
        old_generation.state(),
        GenerationState::Retired
    );

    // 旧 Generation 的 Worker 仍可处理调用。
    let old_result = old_generation
        .worker()
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(old_result, b"v1".to_vec());

    // 新 Generation 正常处理调用。
    let new_result = new_generation
        .worker()
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(new_result, b"v2".to_vec());
}

#[tokio::test]
async fn test_concurrent_plugin_reload() {
    let manager = Arc::new(create_manager());

    // 首先加载初始版本。
    let initial_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    assert_eq!(
        initial_generation.state(),
        GenerationState::Active
    );

    // 同时启动两个热更新任务。
    let manager_v2 = manager.clone();

    let reload_v2 = tokio::spawn(async move {
        manager_v2
            .reload_plugin(
                create_config("v2"),
                "health_check",
                vec![],
            )
            .await
    });

    let manager_v3 = manager.clone();

    let reload_v3 = tokio::spawn(async move {
        manager_v3
            .reload_plugin(
                create_config("v3"),
                "health_check",
                vec![],
            )
            .await
    });

    // 等待两个更新任务完成。
    let generation_v2 = reload_v2
        .await
        .unwrap()
        .unwrap();

    let generation_v3 = reload_v3
        .await
        .unwrap()
        .unwrap();

    // 两个候选版本应该是不同的 Generation。
    assert_ne!(
        generation_v2.id(),
        generation_v3.id()
    );

    // 最终只有一个 Generation 是 Active。
    let current = manager.current().await.unwrap();

    assert_eq!(
        current.state(),
        GenerationState::Active
    );

    // 当前版本必须是两个候选版本之一。
    assert!(
        current.id() == generation_v2.id()
            || current.id() == generation_v3.id()
    );

    // 未成为最终版本的候选应该已经退役。
    let retired_generation =
        if current.id() == generation_v2.id() {
            &generation_v3
        } else {
            &generation_v2
        };

    assert_eq!(
        retired_generation.state(),
        GenerationState::Retired
    );

    // 初始版本也应该已经退役。
    assert_eq!(
        initial_generation.state(),
        GenerationState::Retired
    );

    // 实际调用结果必须与当前 Generation 一致。
    let result = manager
        .call("version", vec![])
        .await
        .unwrap();

    let expected_version = if current.id() == generation_v2.id() {
        b"v2".to_vec()
    } else {
        b"v3".to_vec()
    };

    assert_eq!(result, expected_version);
}

#[tokio::test]
async fn test_in_flight_request_survives_reload() {
    // 两个参与者：
    // 1. v1 Worker 线程
    // 2. 测试线程
    let barrier = Arc::new(Barrier::new(2));

    let manager = Arc::new(
        PluginManager::new(Arc::new(MockRuntime {
            barrier: Some(barrier.clone()),
        })),
    );

    // 加载 v1。
    let old_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    assert_eq!(
        old_generation.state(),
        GenerationState::Active
    );

    // 启动一个正在执行的 v1 请求。
    let request_manager = manager.clone();

    let in_flight_request = tokio::spawn(async move {
        request_manager
            .call("slow_version", vec![])
            .await
    });

    // 等待 v1 Worker 开始执行请求。
    let barrier_for_start = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_start.wait();
    })
    .await
    .unwrap();

    // 此时 v1 请求已经进入 Worker，
    // 并暂停在第二个 barrier.wait()。

    // 执行热更新，激活 v2。
    let new_generation = manager
        .reload_plugin(
            create_config("v2"),
            "health_check",
            vec![],
        )
        .await
        .unwrap();

    assert_eq!(
        old_generation.state(),
        GenerationState::Retired
    );

    assert_eq!(
        new_generation.state(),
        GenerationState::Active
    );

    // 新请求应该使用 v2。
    let new_result = manager
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(new_result, b"v2".to_vec());

    // 释放屏障，让旧请求继续执行。
    let barrier_for_release = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_release.wait();
    })
    .await
    .unwrap();

    // 旧请求应该正常完成，并返回 v1。
    let old_result = in_flight_request
        .await
        .unwrap()
        .unwrap();

    assert_eq!(old_result, b"v1".to_vec());

    // 确认当前版本仍然是 v2。
    let current = manager.current().await.unwrap();

    assert_eq!(
        current.id(),
        new_generation.id()
    );

    assert_eq!(
        current.state(),
        GenerationState::Active
    );
}

// --------------------------------------------------
// Unload Tests
// --------------------------------------------------

#[tokio::test]
async fn test_unload_plugin() {
    let manager = create_manager();

    // 1. 加载插件。
    let generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    assert_eq!(
        generation.state(),
        GenerationState::Active
    );

    // 2. 确认插件已经加载。
    assert!(manager.current().await.is_some());

    // 3. 卸载插件。
    manager
        .unload_plugin()
        .await
        .unwrap();

    // 4. 确认 Generation 已经退役。
    assert_eq!(
        generation.state(),
        GenerationState::Retired
    );

    // 5. 确认当前 Generation 已移除。
    assert!(manager.current().await.is_none());

    // 6. 卸载后调用应该失败。
    let result = manager
        .call("version", vec![])
        .await;

    assert!(result.is_err());

    // 7. 重复卸载应该失败。
    let result = manager.unload_plugin().await;

    assert!(result.is_err());
}

#[tokio::test]
async fn test_unload_preserves_in_flight_request() {
    // 两个参与者：
    // 1. v1 Worker 线程
    // 2. 测试线程
    let barrier = Arc::new(Barrier::new(2));

    let manager = Arc::new(
        PluginManager::new(Arc::new(MockRuntime {
            barrier: Some(barrier.clone()),
        })),
    );

    // 1. 加载 v1。
    let old_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    let exit_handle = old_generation.worker().exit_handle();

    assert_eq!(
        old_generation.state(),
        GenerationState::Active
    );

    // 2. 启动一个正在执行的 v1 请求。
    let request_manager = manager.clone();

    let in_flight_request = tokio::spawn(async move {
        request_manager
            .call("slow_version", vec![])
            .await
    });

    // 3. 等待 v1 Worker 进入 slow_version。
    let barrier_for_start = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_start.wait();
    })
    .await
    .unwrap();

    // 此时请求已经进入 Worker，
    // 并暂停在第二个 barrier.wait()。

    // 4. 卸载插件。
    manager
        .unload_plugin()
        .await
        .unwrap();

    // 5. Manager 已经没有当前 Generation。
    assert!(manager.current().await.is_none());

    // 6. 旧 Generation 已经退役。
    assert_eq!(
        old_generation.state(),
        GenerationState::Retired
    );

    // 7. 在途请求仍然持有 Generation，
    // 因此 Worker 不能退出。
    assert!(!exit_handle.is_exited());

    // 8. 释放屏障，让旧请求继续执行。
    let barrier_for_release = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_release.wait();
    })
    .await
    .unwrap();

    // 9. 旧请求应该正常完成，并返回 v1。
    let result = in_flight_request
        .await
        .unwrap()
        .unwrap();

    assert_eq!(result, b"v1".to_vec());

    // 10. 请求完成后，释放最后一个外部 Generation 引用。
    drop(old_generation);

    // 11. 等待 Worker OS 线程真正退出。
    exit_handle.wait().await.unwrap();

    assert!(exit_handle.is_exited());
}
