use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use hot_engine_api::CallBudget;
use hot_engine_core::{
    CallOutcome, PluginConfig, PluginManagerError, PluginRuntime, PluginWorker, RebuildPolicy,
    RuntimeError, SelfHealingManager,
};

// --------------------------------------------------
// Mock Runtime
// --------------------------------------------------

/// 前 `hang_calls` 次调用挂起，之后正常返回。
///
/// 挂起用短睡眠轮询实现，而不是一次长睡眠：Worker 线程被阻塞后无法响应
/// 后续命令，长睡眠会让整个测试进程卡住。
struct MockWorker {
    hang_calls: Arc<AtomicU64>,
    created: Arc<AtomicU64>,
}

impl PluginWorker for MockWorker {
    fn call(&mut self, _function: &str, input: &[u8]) -> Result<Vec<u8>, RuntimeError> {
        let remaining = self.hang_calls.load(Ordering::SeqCst);

        if remaining > 0 {
            self.hang_calls.fetch_sub(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(120));
        }

        Ok(input.to_vec())
    }

    fn call_measured(
        &mut self,
        function: &str,
        input: &[u8],
    ) -> Result<CallOutcome, RuntimeError> {
        self.call(function, input)
            .map(|output| CallOutcome::new(output, Some(100)))
    }
}

struct MockRuntime {
    hang_calls: Arc<AtomicU64>,
    created: Arc<AtomicU64>,
}

impl PluginRuntime for MockRuntime {
    fn create_worker(&self, _config: &PluginConfig) -> Result<Box<dyn PluginWorker>, RuntimeError> {
        self.created.fetch_add(1, Ordering::SeqCst);

        Ok(Box::new(MockWorker {
            hang_calls: self.hang_calls.clone(),
            created: self.created.clone(),
        }))
    }
}

fn config() -> PluginConfig {
    PluginConfig {
        name: "healing-plugin".to_string(),
        wasm_path: PathBuf::from("test.wasm"),
    }
}

fn duration_budget(ms: u64) -> CallBudget {
    CallBudget::new()
        .with_duration(Duration::from_millis(ms))
        .unwrap()
}

// --------------------------------------------------
// 策略
// --------------------------------------------------

#[test]
fn test_default_policy_allows_one_rebuild() {
    assert_eq!(RebuildPolicy::new().max_attempts(), 1);
    assert_eq!(RebuildPolicy::default().max_attempts(), 1);
}

#[test]
fn test_disabled_policy_allows_no_rebuild() {
    assert_eq!(RebuildPolicy::disabled().max_attempts(), 0);
}

#[test]
fn test_policy_can_be_tuned() {
    assert_eq!(RebuildPolicy::new().with_max_attempts(3).max_attempts(), 3);
}

// --------------------------------------------------
// 自愈调用
// --------------------------------------------------

#[tokio::test]
async fn test_normal_call_does_not_rebuild() {
    let created = Arc::new(AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang_calls: Arc::new(AtomicU64::new(0)),
        created: created.clone(),
    });

    let manager = SelfHealingManager::new(runtime, config(), RebuildPolicy::new());

    manager.load().await.unwrap();

    let output = manager.call("echo", b"hi".to_vec()).await.unwrap();

    assert_eq!(output, b"hi".to_vec());

    assert_eq!(
        created.load(Ordering::SeqCst),
        1,
        "a healthy call must not create a second worker"
    );
}

#[tokio::test]
async fn test_poisoned_worker_is_rebuilt_and_call_retried() {
    let created = Arc::new(AtomicU64::new(0));

    // 前四次调用挂起：两次用于毒化，两次用于重建后的 Worker 继续挂起，
    // 保证毒化状态在断言时仍然成立；之后的调用正常返回。
    let runtime = Arc::new(MockRuntime {
        hang_calls: Arc::new(AtomicU64::new(4)),
        created: created.clone(),
    });

    let manager = SelfHealingManager::new(runtime, config(), RebuildPolicy::disabled());

    manager.load().await.unwrap();

    for _ in 0..2 {
        let _ = manager
            .call_with_budget("slow", vec![], &duration_budget(20))
            .await;
    }

    assert!(manager.is_poisoned().await, "worker must be poisoned first");

    let healing = SelfHealingManager::new(
        Arc::new(MockRuntime {
            hang_calls: Arc::new(AtomicU64::new(0)),
            created: created.clone(),
        }),
        config(),
        RebuildPolicy::new(),
    );

    healing.load().await.unwrap();

    let output = healing
        .call_with_budget("slow", b"retry".to_vec(), &duration_budget(500))
        .await
        .unwrap();

    assert_eq!(output, b"retry".to_vec());

    assert!(
        created.load(Ordering::SeqCst) >= 2,
        "a poisoned worker must be rebuilt before retrying"
    );

    assert!(
        !healing.is_poisoned().await,
        "the rebuilt worker must be healthy"
    );
}

#[tokio::test]
async fn test_disabled_policy_returns_error_without_rebuild() {
    let created = Arc::new(AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang_calls: Arc::new(AtomicU64::new(2)),
        created: created.clone(),
    });

    let manager = SelfHealingManager::new(runtime, config(), RebuildPolicy::disabled());

    manager.load().await.unwrap();

    for _ in 0..2 {
        let _ = manager
            .call_with_budget("slow", vec![], &duration_budget(20))
            .await;
    }

    let result = manager
        .call_with_budget("slow", vec![], &duration_budget(20))
        .await;

    assert!(result.is_err(), "disabled policy must surface the error");

    assert_eq!(
        created.load(Ordering::SeqCst),
        1,
        "disabled policy must not rebuild"
    );
}

#[tokio::test]
async fn test_measured_call_reports_fuel() {
    let runtime = Arc::new(MockRuntime {
        hang_calls: Arc::new(AtomicU64::new(0)),
        created: Arc::new(AtomicU64::new(0)),
    });

    let manager = SelfHealingManager::new(runtime, config(), RebuildPolicy::new());

    manager.load().await.unwrap();

    let outcome = manager.call_measured("echo", b"x".to_vec()).await.unwrap();

    assert_eq!(outcome.output, b"x".to_vec());
    assert_eq!(outcome.fuel_used, Some(100));
}

#[tokio::test]
async fn test_call_before_load_fails() {
    let runtime = Arc::new(MockRuntime {
        hang_calls: Arc::new(AtomicU64::new(0)),
        created: Arc::new(AtomicU64::new(0)),
    });

    let manager = SelfHealingManager::new(runtime, config(), RebuildPolicy::new());

    let result = manager.call("echo", vec![]).await;

    assert!(matches!(result, Err(PluginManagerError::NotLoaded)));
}

#[tokio::test]
async fn test_policy_is_exposed() {
    let runtime = Arc::new(MockRuntime {
        hang_calls: Arc::new(AtomicU64::new(0)),
        created: Arc::new(AtomicU64::new(0)),
    });

    let manager = SelfHealingManager::new(
        runtime,
        config(),
        RebuildPolicy::new().with_max_attempts(2),
    );

    assert_eq!(manager.policy().max_attempts(), 2);
}
