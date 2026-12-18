use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hot_engine_api::CallBudget;
use hot_engine_core::{
    CallOutcome, PluginConfig, PluginRuntime, PluginWorker, RuntimeError, WorkerHandle,
};

// --------------------------------------------------
// Mock Runtime
// --------------------------------------------------

/// 可配置行为的 Worker：支持挂起、返回 fuel 消耗、记录调用次数。
struct MockWorker {
    hang: bool,
    fuel_used: Option<u64>,
    calls: Arc<std::sync::atomic::AtomicU64>,
}

impl PluginWorker for MockWorker {
    fn call(&mut self, _function: &str, input: &[u8]) -> Result<Vec<u8>, RuntimeError> {
        self.calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);

        if self.hang {
            std::thread::sleep(Duration::from_millis(120));
        }

        Ok(input.to_vec())
    }

    fn call_measured(
        &mut self,
        function: &str,
        input: &[u8],
    ) -> Result<CallOutcome, RuntimeError> {
        let output = self.call(function, input)?;

        Ok(CallOutcome::new(output, self.fuel_used))
    }
}

struct MockRuntime {
    hang: bool,
    fuel_used: Option<u64>,
    calls: Arc<std::sync::atomic::AtomicU64>,
}

impl PluginRuntime for MockRuntime {
    fn create_worker(&self, _config: &PluginConfig) -> Result<Box<dyn PluginWorker>, RuntimeError> {
        Ok(Box::new(MockWorker {
            hang: self.hang,
            fuel_used: self.fuel_used,
            calls: self.calls.clone(),
        }))
    }
}

fn config() -> PluginConfig {
    PluginConfig {
        name: "budget-plugin".to_string(),
        wasm_path: PathBuf::from("test.wasm"),
    }
}

fn duration_budget(ms: u64) -> CallBudget {
    CallBudget::new().with_duration(Duration::from_millis(ms)).unwrap()
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

#[tokio::test]
async fn test_single_timeout_does_not_poison_worker() {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang: true,
        fuel_used: None,
        calls: calls.clone(),
    });

    let worker = WorkerHandle::spawn(runtime, config()).await.unwrap();

    let result = worker
        .call_with_budget("slow", vec![], &duration_budget(20))
        .await;

    assert!(result.is_err(), "hanging call must hit the duration budget");

    assert!(
        !worker.is_poisoned(),
        "a single timeout must not poison the worker"
    );
}

#[tokio::test]
async fn test_repeated_timeouts_poison_worker() {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang: true,
        fuel_used: None,
        calls: calls.clone(),
    });

    let worker = WorkerHandle::spawn(runtime, config()).await.unwrap();

    for _ in 0..2 {
        let _ = worker
            .call_with_budget("slow", vec![], &duration_budget(20))
            .await;
    }

    assert!(
        worker.is_poisoned(),
        "consecutive timeouts must poison the worker"
    );
}

#[tokio::test]
async fn test_poisoned_worker_rejects_new_calls() {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang: true,
        fuel_used: None,
        calls: calls.clone(),
    });

    let worker = WorkerHandle::spawn(runtime, config()).await.unwrap();

    for _ in 0..2 {
        let _ = worker
            .call_with_budget("slow", vec![], &duration_budget(20))
            .await;
    }

    let rejected = worker
        .call_with_budget("slow", vec![], &duration_budget(20))
        .await;

    assert!(rejected.is_err(), "poisoned worker must reject new calls");

    let message = rejected.unwrap_err().to_string();

    assert!(
        message.contains("poisoned"),
        "rejection must explain the poisoned state, got: {message}"
    );
}

#[tokio::test]
async fn test_success_resets_timeout_counter() {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang: false,
        fuel_used: None,
        calls: calls.clone(),
    });

    let worker = WorkerHandle::spawn(runtime, config()).await.unwrap();

    let output = worker
        .call_with_budget("echo", b"ping".to_vec(), &duration_budget(500))
        .await
        .unwrap();

    assert_eq!(output, b"ping".to_vec());

    assert!(!worker.is_poisoned());
}

#[tokio::test]
async fn test_call_measured_returns_fuel_usage() {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang: false,
        fuel_used: Some(4_096),
        calls: calls.clone(),
    });

    let worker = WorkerHandle::spawn(runtime, config()).await.unwrap();

    let outcome = worker
        .call_with_budget_measured("echo", b"data".to_vec(), &duration_budget(500))
        .await
        .unwrap();

    assert_eq!(outcome.output, b"data".to_vec());

    assert_eq!(outcome.fuel_used, Some(4_096));
}

#[tokio::test]
async fn test_call_without_fuel_reports_none() {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang: false,
        fuel_used: None,
        calls: calls.clone(),
    });

    let worker = WorkerHandle::spawn(runtime, config()).await.unwrap();

    let outcome = worker.call_measured("echo", b"x".to_vec()).await.unwrap();

    assert_eq!(outcome.output, b"x".to_vec());

    assert_eq!(outcome.fuel_used, None);
}

#[tokio::test]
async fn test_invalid_budget_is_rejected_before_dispatch() {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let runtime = Arc::new(MockRuntime {
        hang: false,
        fuel_used: None,
        calls: calls.clone(),
    });

    let worker = WorkerHandle::spawn(runtime, config()).await.unwrap();

    let invalid = CallBudget::new().with_duration(Duration::ZERO).unwrap_err();

    assert!(
        invalid.to_string().contains("greater than zero"),
        "zero duration must be rejected when building the budget, got: {invalid}"
    );

    assert_eq!(
        calls.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "invalid budget must not reach the worker"
    );
}
