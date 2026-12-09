
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use hot_engine_core::{
    Generation,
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
async fn test_generation_drop_releases_worker() {
    let dropped = Arc::new(AtomicBool::new(false));

    let runtime = Arc::new(MockRuntime {
        dropped: dropped.clone(),
    });

    let config = PluginConfig {
        name: "generation-test".to_string(),
        wasm_path: PathBuf::from("test.wasm"),
    };

    // 1. 创建 Worker。
    let worker = WorkerHandle::spawn(
        runtime,
        config,
    )
    .await
    .unwrap();

    // 2. 提前取得退出观察句柄。
    let exit_handle = worker.exit_handle();

    // 3. 将 Worker 移交给 Generation。
    let generation = Arc::new(
        Generation::new("generation-test", worker),
    );

    // 4. 创建额外引用，模拟正在执行的旧请求。
    let request_generation = generation.clone();

    // 5. 释放 Manager 持有的 Generation。
    drop(generation);

    // 请求仍持有 Generation，因此 Worker 不能退出。
    assert!(!exit_handle.is_exited());
    assert!(!dropped.load(Ordering::Acquire));

    // 6. 模拟旧请求完成，释放最后一个 Generation 引用。
    drop(request_generation);

    // 7. 等待 Worker OS 线程真正结束。
    exit_handle.wait().await.unwrap();

    // 8. 确认 Worker 已经退出并销毁。
    assert!(exit_handle.is_exited());
    assert!(dropped.load(Ordering::Acquire));
}
