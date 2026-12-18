use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;

use tokio::sync::{mpsc, oneshot, watch};

use hot_engine_api::CallBudget;

use crate::runtime::{CallOutcome, PluginConfig, PluginRuntime, PluginWorker, RuntimeError};

const WORKER_QUEUE_CAPACITY: usize = 64;

/// 连续超时达到该次数后，Worker 被判定为 poisoned。
const POISON_TIMEOUT_THRESHOLD: u32 = 2;

/// Worker 退出状态。
pub struct WorkerExitState {
    joined: watch::Sender<Option<Result<(), String>>>,
    /// 常驻接收端：保证 watch 通道永不关闭。
    ///
    /// 若通道内没有任何接收端，`send()` 会静默失败并丢弃退出结果，
    /// 导致 `WorkerExitHandle::wait()` 在 subscribe 之前错过 send 时
    /// 永远等待一个不会发生的变更（挂死）。该接收端从不读取，
    /// 仅用于维持通道存活；真实观察者通过 `Sender::subscribe()` 获取。
    _keepalive: watch::Receiver<Option<Result<(), String>>>,
}

/// 独立的 Worker 退出观察句柄。
///
/// 可以被多个观察者同时持有。
#[derive(Clone)]
pub struct WorkerExitHandle {
    state: Arc<WorkerExitState>,
}

impl WorkerExitHandle {
    /// OS 线程是否已经完成 join。
    pub fn is_exited(&self) -> bool {
        self.state.joined.borrow().is_some()
    }

    /// 等待 Worker OS 线程真正结束。
    pub async fn wait(&self) -> Result<(), RuntimeError> {
        let mut receiver = self.state.joined.subscribe();

        loop {
            if let Some(result) = receiver.borrow_and_update().clone() {
                return result.map_err(|message| RuntimeError::new(message));
            }

            receiver
                .changed()
                .await
                .map_err(|_| RuntimeError::new("worker exit notification channel closed"))?;
        }
    }
}

enum WorkerCommand {
    Call {
        function: String,
        input: Vec<u8>,
        fuel: Option<u64>,
        response: oneshot::Sender<Result<CallOutcome, RuntimeError>>,
    },
}

/// 连续超时计数与 poisoned 标记。
///
/// 时长预算超时只让调用方返回，Worker 线程仍在执行死循环；
/// 连续超时达到阈值后标记 poisoned，由上层重建 Worker。
struct WorkerHealth {
    consecutive_timeouts: AtomicU32,
    poisoned: AtomicBool,
}

impl WorkerHealth {
    fn new() -> Self {
        Self {
            consecutive_timeouts: AtomicU32::new(0),
            poisoned: AtomicBool::new(false),
        }
    }

    fn record_success(&self) {
        self.consecutive_timeouts.store(0, Ordering::SeqCst);
    }

    fn record_timeout(&self) {
        let previous = self.consecutive_timeouts.fetch_add(1, Ordering::SeqCst);

        if previous + 1 >= POISON_TIMEOUT_THRESHOLD {
            self.poisoned.store(true, Ordering::SeqCst);
        }
    }

    fn is_poisoned(&self) -> bool {
        self.poisoned.load(Ordering::SeqCst)
    }
}

pub struct WorkerHandle {
    sender: mpsc::Sender<WorkerCommand>,
    exit_state: Arc<WorkerExitState>,
    health: Arc<WorkerHealth>,
}

impl WorkerHandle {
    pub async fn spawn(
        runtime: Arc<dyn PluginRuntime>,
        config: PluginConfig,
    ) -> Result<Self, RuntimeError> {
        let (sender, mut receiver) = mpsc::channel::<WorkerCommand>(WORKER_QUEUE_CAPACITY);

        let (ready_sender, ready_receiver) = oneshot::channel::<Result<(), RuntimeError>>();

        // keepalive 接收端常驻于 exit_state，保证 join 结果不会因
        // “观察者尚未 subscribe”而丢失（tokio watch 在无接收端时 send 静默失败）。
        let (joined_sender, keepalive_receiver) = watch::channel::<Option<Result<(), String>>>(None);

        let exit_state = Arc::new(WorkerExitState {
            joined: joined_sender.clone(),
            _keepalive: keepalive_receiver,
        });

        let join_handle = thread::Builder::new()
            .name(format!("plugin-worker-{}", config.name))
            .spawn(move || {
                let mut worker = match runtime.create_worker(&config) {
                    Ok(worker) => worker,
                    Err(error) => {
                        let _ = ready_sender.send(Err(error));
                        return;
                    }
                };

                if ready_sender.send(Ok(())).is_err() {
                    return;
                }

                run_worker(&mut *worker, &mut receiver);

                // Worker 实例在退出前销毁。
                drop(worker);
            })
            .map_err(|error| {
                RuntimeError::new(format!("failed to spawn worker thread: {error}"))
            })?;

        // 始终安排后台任务负责 join。
        //
        // 即使没有任何 WorkerExitHandle 调用 wait()，
        // OS 线程结束后也会被回收。
        tokio::task::spawn_blocking(move || {
            let result = join_handle
                .join()
                .map_err(|_| "worker thread panicked".to_string());

            let _ = joined_sender.send(Some(result));
        });

        match ready_receiver.await {
            Ok(Ok(())) => Ok(Self {
                sender,
                exit_state,
                health: Arc::new(WorkerHealth::new()),
            }),

            Ok(Err(error)) => {
                let exit_handle = WorkerExitHandle { state: exit_state };

                let _ = exit_handle.wait().await;

                Err(error)
            }

            Err(_) => {
                let exit_handle = WorkerExitHandle { state: exit_state };

                let _ = exit_handle.wait().await;

                Err(RuntimeError::new(
                    "worker exited before initialization completed",
                ))
            }
        }
    }

    pub async fn call(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, RuntimeError> {
        self.call_measured(function, input)
            .await
            .map(CallOutcome::into_output)
    }

    pub async fn call_measured(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<CallOutcome, RuntimeError> {
        let (response_sender, response_receiver) = oneshot::channel();

        let command = WorkerCommand::Call {
            function: function.into(),
            input,
            fuel: None,
            response: response_sender,
        };

        self.sender
            .send(command)
            .await
            .map_err(|_| RuntimeError::new("worker is no longer available"))?;

        let outcome = response_receiver
            .await
            .map_err(|_| RuntimeError::new("worker dropped the call response"))??;

        self.health.record_success();

        Ok(outcome)
    }

    pub async fn call_with_budget(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<Vec<u8>, RuntimeError> {
        self.call_with_budget_measured(function, input, budget)
            .await
            .map(CallOutcome::into_output)
    }

    pub async fn call_with_budget_measured(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<CallOutcome, RuntimeError> {
        budget.validate().map_err(|error| RuntimeError::new(error.to_string()))?;

        if self.health.is_poisoned() {
            return Err(RuntimeError::new(
                "worker is poisoned after repeated call budget timeouts and must be rebuilt",
            ));
        }

        let function = function.into();
        let (response_sender, response_receiver) = oneshot::channel();

        let command = WorkerCommand::Call {
            function: function.clone(),
            input,
            fuel: budget.max_fuel(),
            response: response_sender,
        };

        self.sender
            .send(command)
            .await
            .map_err(|_| RuntimeError::new("worker is no longer available"))?;

        let received = match budget.max_duration() {
            Some(limit) => match tokio::time::timeout(limit, response_receiver).await {
                Ok(received) => received,
                Err(_) => {
                    self.health.record_timeout();

                    return Err(RuntimeError::new(format!(
                        "call '{}' exceeded call budget of {} ms",
                        function,
                        limit.as_millis()
                    )));
                }
            },
            None => response_receiver.await,
        };

        let outcome = received.map_err(|_| RuntimeError::new("worker dropped the call response"))??;

        self.health.record_success();

        Ok(outcome)
    }

    pub fn is_closed(&self) -> bool {
        self.sender.is_closed()
    }

    /// Worker 是否因连续超时被判定为不可继续使用。
    pub fn is_poisoned(&self) -> bool {
        self.health.is_poisoned()
    }

    /// 获取独立的退出观察句柄。
    pub fn exit_handle(&self) -> WorkerExitHandle {
        WorkerExitHandle {
            state: self.exit_state.clone(),
        }
    }

    /// 关闭 Worker，并等待线程退出。
    pub async fn shutdown(self) -> Result<(), RuntimeError> {
        let exit_handle = self.exit_handle();

        drop(self);

        exit_handle.wait().await
    }
}

fn run_worker(worker: &mut dyn PluginWorker, receiver: &mut mpsc::Receiver<WorkerCommand>) {
    let baseline_fuel = worker.fuel_limit();

    while let Some(command) = receiver.blocking_recv() {
        match command {
            WorkerCommand::Call {
                function,
                input,
                fuel,
                response,
            } => {
                if let Some(target) = fuel.or(baseline_fuel) {
                    worker.set_fuel_limit(target);
                }

                let result = worker.call_measured(&function, &input);
                let _ = response.send(result);
            }
        }
    }
}
