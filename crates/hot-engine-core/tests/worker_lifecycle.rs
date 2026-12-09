use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use hot_engine_core::{
    PluginConfig,
    PluginRuntime,
    PluginWorker,
    RuntimeError,
    WorkerHandle,
};

// --------------------------------------------------
// Mock Runtime
// --------------------------------------------------

struct MockRuntime {
    dropped: Arc<AtomicBool>,
}

struct MockWorker {
    dropped: Arc<AtomicBool>,
}

impl PluginRuntime for MockRuntime {
    fn create_worker(
        &self,
        _config: &PluginConfig,
    ) -> Result<Box<dyn PluginWorker>, RuntimeError> {
        Ok(Box::new(MockWorker {
            dropped: self.dropped.clone(),
        }))
    }
}

impl PluginWorker for MockWorker {
    fn call(
        &mut self,
        _function: &str,
        input: &[u8],
    ) -> Result<Vec<u8>, RuntimeError> {
        Ok(input.to_vec())
    }
}

impl Drop for MockWorker {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
    }
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

#[tokio::test]
async fn test_worker_thread_exit_confirmation() {
    let dropped = Arc::new(AtomicBool::new(false));

    let runtime = Arc::new(MockRuntime {
        dropped: dropped.clone(),
    });

    let config = PluginConfig {
        name: "test-plugin".to_string(),
        wasm_path: PathBuf::from("test.wasm"),
    };

    // 1. 创建 Worker。
    let worker = WorkerHandle::spawn(
        runtime,
        config,
    )
    .await
    .unwrap();

    // 2. 获取独立退出观察句柄。
    let mut exit_handle = worker.exit_handle();

    assert!(!exit_handle.is_exited());

    // 3. 验证 Worker 正常调用。
    let result = worker
        .call("echo", b"hello".to_vec())
        .await
        .unwrap();

    assert_eq!(result, b"hello".to_vec());

    // 4. 释放最后一个 WorkerHandle。
    drop(worker);

    // 5. 等待 OS 线程真正退出。
    exit_handle.wait().await;

    // 6. 确认退出通知已经发出。
    assert!(exit_handle.is_exited());

    // 7. 确认 Worker 实例已经销毁。
    assert!(dropped.load(Ordering::Acquire));
}