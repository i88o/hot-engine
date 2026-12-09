use std::path::PathBuf;
use std::sync::{Arc, Barrier};

use hot_engine_api::{PluginConfig, PluginId};
use hot_engine_core::{
    PluginRegistry, PluginRegistryError, PluginRuntime, PluginWorker, RuntimeError,
};

struct MockRuntime {
    barrier: Option<Arc<Barrier>>,
}

struct MockWorker {
    version: String,
    barrier: Option<Arc<Barrier>>,
}

impl PluginRuntime for MockRuntime {
    fn create_worker(&self, config: &PluginConfig) -> Result<Box<dyn PluginWorker>, RuntimeError> {
        Ok(Box::new(MockWorker {
            version: config.name.clone(),
            barrier: self.barrier.clone(),
        }))
    }
}

impl PluginWorker for MockWorker {
    fn call(&mut self, function: &str, _input: &[u8]) -> Result<Vec<u8>, RuntimeError> {
        match function {
            "version" => Ok(self.version.as_bytes().to_vec()),

            "health_check" => {
                if self.version == "bad" {
                    return Err(RuntimeError::new("health check failed"));
                }

                // 在测试 Reload / Unload 并发时，
                // 让 v2 的健康检查暂停，制造可控的竞争窗口。
                if self.version == "v2" {
                    if let Some(barrier) = &self.barrier {
                        barrier.wait();
                        barrier.wait();
                    }
                }

                Ok(b"ok".to_vec())
            }
            "slow_version" => {
                if self.version == "v1" {
                    let barrier = self
                        .barrier
                        .as_ref()
                        .ok_or_else(|| RuntimeError::new("barrier is not configured"))?;

                    // 通知测试线程：请求已经进入 Worker。
                    barrier.wait();

                    // 等待测试线程完成 unload。
                    barrier.wait();
                }

                Ok(self.version.as_bytes().to_vec())
            }

            _ => Err(RuntimeError::new(format!("unknown function: {}", function))),
        }
    }
}

fn create_registry() -> PluginRegistry {
    let runtime = Arc::new(MockRuntime { barrier: None });

    PluginRegistry::new(runtime)
}

fn create_registry_with_barrier(barrier: Arc<Barrier>) -> PluginRegistry {
    let runtime = Arc::new(MockRuntime {
        barrier: Some(barrier),
    });

    PluginRegistry::new(runtime)
}

fn create_config(name: &str, _version: &str) -> PluginConfig {
    PluginConfig::new(name.to_string(), PathBuf::from("mock.wasm"))
}

fn create_plugin_id(id: &str) -> PluginId {
    PluginId::new(id)
}

#[tokio::test]
async fn test_registry_initially_empty() {
    let registry = create_registry();

    assert_eq!(registry.len().await, 0);
    assert!(registry.is_empty().await);
}

#[tokio::test]
async fn test_load_plugin() {
    let registry = create_registry();
    let plugin_id = create_plugin_id("payment");

    registry
        .load_plugin(plugin_id.clone(), create_config("v1", "v1"))
        .await
        .unwrap();

    assert!(registry.contains(&plugin_id).await);
    assert_eq!(registry.len().await, 1);

    let result = registry.call(&plugin_id, "version", vec![]).await.unwrap();

    assert_eq!(result, b"v1".to_vec());
}

#[tokio::test]
async fn test_duplicate_plugin_rejected() {
    let registry = create_registry();
    let plugin_id = create_plugin_id("payment");

    registry
        .load_plugin(plugin_id.clone(), create_config("v1", "v1"))
        .await
        .unwrap();

    let result = registry
        .load_plugin(plugin_id.clone(), create_config("v2", "v2"))
        .await;

    assert!(matches!(result, Err(PluginRegistryError::AlreadyExists(_))));

    assert_eq!(registry.len().await, 1);

    let current = registry.call(&plugin_id, "version", vec![]).await.unwrap();

    assert_eq!(current, b"v1".to_vec());
}

#[tokio::test]
async fn test_multiple_plugins_independent() {
    let registry = create_registry();

    let payment_id = create_plugin_id("payment");
    let order_id = create_plugin_id("order");

    registry
        .load_plugin(payment_id.clone(), create_config("v1", "v1"))
        .await
        .unwrap();

    registry
        .load_plugin(order_id.clone(), create_config("v2", "v2"))
        .await
        .unwrap();

    assert_eq!(registry.len().await, 2);

    let payment_result = registry.call(&payment_id, "version", vec![]).await.unwrap();

    let order_result = registry.call(&order_id, "version", vec![]).await.unwrap();

    assert_eq!(payment_result, b"v1".to_vec());
    assert_eq!(order_result, b"v2".to_vec());

    registry.unload_plugin(&payment_id).await.unwrap();

    assert!(!registry.contains(&payment_id).await);
    assert!(registry.contains(&order_id).await);

    let order_result = registry.call(&order_id, "version", vec![]).await.unwrap();

    assert_eq!(order_result, b"v2".to_vec());
}

#[tokio::test]
async fn test_unload_plugin() {
    let registry = create_registry();
    let plugin_id = create_plugin_id("payment");

    registry
        .load_plugin(plugin_id.clone(), create_config("v1", "v1"))
        .await
        .unwrap();

    assert!(registry.contains(&plugin_id).await);

    registry.unload_plugin(&plugin_id).await.unwrap();

    assert!(!registry.contains(&plugin_id).await);
    assert_eq!(registry.len().await, 0);

    let result = registry.call(&plugin_id, "version", vec![]).await;

    assert!(matches!(result, Err(PluginRegistryError::NotFound(_))));
}

#[tokio::test]
async fn test_concurrent_duplicate_registration() {
    let registry = Arc::new(create_registry());
    let plugin_id = create_plugin_id("payment");

    let registry_a = registry.clone();
    let plugin_id_a = plugin_id.clone();

    let task_a = tokio::spawn(async move {
        registry_a
            .load_plugin(plugin_id_a, create_config("v1", "v1"))
            .await
    });

    let registry_b = registry.clone();
    let plugin_id_b = plugin_id.clone();

    let task_b = tokio::spawn(async move {
        registry_b
            .load_plugin(plugin_id_b, create_config("v2", "v2"))
            .await
    });

    let result_a = task_a.await.unwrap();
    let result_b = task_b.await.unwrap();

    let success_count = usize::from(result_a.is_ok()) + usize::from(result_b.is_ok());

    let duplicate_count = usize::from(matches!(
        result_a,
        Err(PluginRegistryError::AlreadyExists(_))
    )) + usize::from(matches!(
        result_b,
        Err(PluginRegistryError::AlreadyExists(_))
    ));

    assert_eq!(success_count, 1);
    assert_eq!(duplicate_count, 1);
    assert_eq!(registry.len().await, 1);
}

#[tokio::test]
async fn test_unload_preserves_in_flight_request() {
    let barrier = Arc::new(Barrier::new(2));

    let registry = Arc::new(create_registry_with_barrier(barrier.clone()));

    let plugin_id = create_plugin_id("payment");

    registry
        .load_plugin(plugin_id.clone(), create_config("v1", "v1"))
        .await
        .unwrap();

    // 启动一个正在执行的插件请求。
    let request_registry = registry.clone();
    let request_plugin_id = plugin_id.clone();

    let in_flight_request = tokio::spawn(async move {
        request_registry
            .call(&request_plugin_id, "slow_version", vec![])
            .await
    });

    // 等待 Worker 确认已经进入 slow_version。
    let barrier_for_start = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_start.wait();
    })
    .await
    .unwrap();

    // 此时请求仍在使用旧 Generation。
    // unload 应该可以移除注册项，但不能破坏正在执行的请求。
    registry.unload_plugin(&plugin_id).await.unwrap();

    assert!(!registry.contains(&plugin_id).await);

    // 释放 Worker，让在途请求继续执行。
    let barrier_for_release = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_release.wait();
    })
    .await
    .unwrap();

    // 在途请求应当正常完成。
    let result = in_flight_request.await.unwrap().unwrap();

    assert_eq!(result, b"v1".to_vec());

    // 卸载之后，新请求应当无法找到插件。
    let result = registry.call(&plugin_id, "version", vec![]).await;

    assert!(matches!(result, Err(PluginRegistryError::NotFound(_))));
}
#[tokio::test]
async fn test_reload_and_unload_are_serialized() {
    let barrier = Arc::new(Barrier::new(2));

    let registry = Arc::new(create_registry_with_barrier(barrier.clone()));

    let plugin_id = create_plugin_id("payment");

    // 先加载 v1。
    registry
        .load_plugin(plugin_id.clone(), create_config("v1", "v1"))
        .await
        .unwrap();

    // 启动 Reload。v2 的 health_check 会停在 Barrier。
    let reload_registry = registry.clone();
    let reload_plugin_id = plugin_id.clone();

    let reload_task = tokio::spawn(async move {
        reload_registry
            .reload_plugin(
                &reload_plugin_id,
                create_config("v2", "v2"),
                "health_check",
                vec![],
            )
            .await
    });

    // 等待 v2 进入 health_check。
    let barrier_for_start = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_start.wait();
    })
    .await
    .unwrap();

    // Reload 尚未完成，此时启动 Unload。
    let unload_registry = registry.clone();
    let unload_plugin_id = plugin_id.clone();

    let mut unload_task =
        tokio::spawn(async move { unload_registry.unload_plugin(&unload_plugin_id).await });

    // 给 Unload 一个运行机会。
    // 如果操作锁正常工作，Unload 此时应该仍在等待 Reload。
    tokio::task::yield_now().await;
    assert!(
        !unload_task.is_finished(),
        "Unload should wait for Reload to finish"
    );

    // 释放 v2 的健康检查。
    let barrier_for_release = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_release.wait();
    })
    .await
    .unwrap();

    // Reload 应当成功。
    reload_task.await.unwrap().unwrap();

    // Reload 完成后，Unload 才能完成。
    unload_task.await.unwrap().unwrap();

    // 最终插件已经卸载。
    assert!(!registry.contains(&plugin_id).await);
    assert_eq!(registry.len().await, 0);
}

#[tokio::test]
async fn test_unload_then_reload_same_plugin_id() {
    let barrier = Arc::new(Barrier::new(2));

    let registry = Arc::new(create_registry_with_barrier(barrier.clone()));

    let plugin_id = create_plugin_id("payment");

    // 第一次注册：v1。
    registry
        .load_plugin(plugin_id.clone(), create_config("v1", "v1"))
        .await
        .unwrap();

    // 开始 Reload 到 v2。
    // v2 的 health_check 会暂停在 Barrier。
    let reload_registry = registry.clone();
    let reload_plugin_id = plugin_id.clone();

    let reload_task = tokio::spawn(async move {
        reload_registry
            .reload_plugin(
                &reload_plugin_id,
                create_config("v2", "v2"),
                "health_check",
                vec![],
            )
            .await
    });

    // 等待 v2 进入 health_check。
    let barrier_for_start = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_start.wait();
    })
    .await
    .unwrap();

    // Reload 尚未完成，先发起 Unload。
    let unload_registry = registry.clone();
    let unload_plugin_id = plugin_id.clone();

    let unload_task =
        tokio::spawn(async move { unload_registry.unload_plugin(&unload_plugin_id).await });

    // 让 Unload 有机会进入操作锁等待队列。
    tokio::task::yield_now().await;

    // 随后发起相同 PluginId 的重新注册。
    let load_registry = registry.clone();
    let load_plugin_id = plugin_id.clone();

    let load_task = tokio::spawn(async move {
        load_registry
            .load_plugin(load_plugin_id, create_config("v3", "v3"))
            .await
    });

    // 让 Load 有机会进入操作锁等待队列。
    tokio::task::yield_now().await;

    // 释放 v2 的健康检查。
    let barrier_for_release = barrier.clone();

    tokio::task::spawn_blocking(move || {
        barrier_for_release.wait();
    })
    .await
    .unwrap();

    // Reload 应当成功。
    reload_task.await.unwrap().unwrap();

    // Unload 应当在 Reload 之后完成。
    unload_task.await.unwrap().unwrap();

    // Load 应当在 Unload 之后完成。
    load_task.await.unwrap().unwrap();

    // 最终 Registry 中应该存在重新加载的插件。
    assert!(registry.contains(&plugin_id).await);
    assert_eq!(registry.len().await, 1);

    // 确认最终运行的是 v3，而不是旧版本。
    let result = registry.call(&plugin_id, "version", vec![]).await.unwrap();

    assert_eq!(result, b"v3".to_vec());
}
