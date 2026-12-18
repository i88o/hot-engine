#![doc = "Hot Engine: a Rust library for managing multiple WebAssembly plugins with hot reload support."]
//! # hot-engine
//!
//! `hot-engine` manages a set of WebAssembly plugins on top of the [wasmi] interpreter and
//! exposes a facade that combines the plugin registry, runtime, and a set of dependency-free
//! governance modules (statistics, audit, circuit breaking, health, alerting, configuration,
//! file validation and persistence).
//!
//! [wasmi]: https://crates.io/crates/wasmi
//!
//! ## Feature overview
//!
//! | Area | Modules |
//! | --- | --- |
//! | Core lifecycle | [`HotEngine`], [`PluginConfig`], [`PluginId`] |
//! | Observability | `stats`, `audit`, `audit_query`, `audit_export`, `metrics_export`, `metrics_compare`, `window`, `trace`, `diagnostics`, `text_table` |
//! | Stability | `breaker`, `health`, `alert`, `retry`, `retry_queue`, `idempotency`, `limiter`, `quota`, `canary`, `plugin_locks` |
//! | Safety | `guard`, `pipeline`, `trust`, `redact`, `bloom` |
//! | Configuration | `options`, `ini`, `env_config`, `inventory`, `version_set`, `upgrade`, `catalog`, `json_builder` |
//! | Files and utilities | `fsx`, `fs_watch`, `clock`, `text_util`, `call_request` |
//!
//! ## Quick start
//!
//! ```no_run
//! use hot_engine::{HotEngine, PluginConfig, PluginId};
//!
//! # async fn run() -> hot_engine::Result<()> {
//! let engine = HotEngine::new();
//! let coupon = PluginId::from("coupon");
//!
//! engine
//!     .load_plugin(
//!         coupon.clone(),
//!         PluginConfig::new("coupon", "plugins/coupon-1.0.0.wasm"),
//!     )
//!     .await?;
//!
//! let output = engine.call(&coupon, "apply", b"{\"amount\":100}".to_vec()).await?;
//! assert!(!output.is_empty());
//!
//! engine
//!     .reload_plugin(
//!         &coupon,
//!         PluginConfig::new("coupon", "plugins/coupon-1.0.1.wasm"),
//!         "health_check",
//!         Vec::new(),
//!     )
//!     .await?;
//!
//! engine.unload_plugin(&coupon).await?;
//! # Ok(())
//! # }
//! ```
//!
//! ## Guarded hot reload
//!
//! ```no_run
//! use hot_engine::{
//!     decide, LoadGate, TrustStore, UpgradeDecision, UpgradePolicy, VersionRange, WasmFileGuard,
//! };
//! use std::sync::Arc;
//!
//! # fn run() -> hot_engine::Result<()> {
//! let trust = Arc::new(TrustStore::new());
//! trust.trust("coupon", 0x0000_abcd_0000_abcd)?;
//!
//! let gate = LoadGate::new(WasmFileGuard::new(64 * 1024 * 1024)?)
//!     .with_trust(Arc::clone(&trust))
//!     .with_version_range(VersionRange::parse(">=1.0.0, <2.0.0")?);
//!
//! if let UpgradeDecision::Apply { .. } = decide(UpgradePolicy::MinorAndPatch, "1.0.0", "1.1.0") {
//!     let decision = gate.require("coupon", "plugins/coupon-1.1.0.wasm", Some("1.1.0"))?;
//!     println!("{}", decision.to_text());
//! }
//! # Ok(())
//! # }
//! ```
//!
//! ## Observability
//!
//! ```no_run
//! use hot_engine::{AlertEngine, MetricsExporter};
//!
//! # fn run(engine: &hot_engine::HotEngine) -> hot_engine::Result<()> {
//! let snapshots = engine.stats().snapshots();
//! let csv = MetricsExporter::new().to_csv(&snapshots);
//!
//! let alerts = AlertEngine::default_rules()?
//!     .evaluate(&snapshots, &engine.breakers().snapshots());
//!
//! for alert in &alerts {
//!     println!("{}", alert.describe());
//! }
//! # let _ = csv;
//! # Ok(())
//! # }
//! ```
//!
//! ## Error handling
//!
//! Every fallible API returns [`Result`] with [`HotEngineError`]. Parameter validation failures
//! map to `Configuration`, runtime state failures map to `Internal`, and execution failures map
//! to `Runtime` / `HealthCheck` / `Unload`.
//!
//! ## Module documentation
//!
//! See `docs/FEATURES.md` in the repository for a full functional reference with API tables,
//! usage flows and persistence formats.
//!
//! ## License
//!
//! MIT

use std::sync::Arc;
use std::time::Instant;

use hot_engine_core::{PluginManagerError, PluginRegistry, PluginRegistryError};
use hot_engine_runtime::ExtismPluginRuntime;

// --------------------------------------------------
// Public API
// --------------------------------------------------

pub use hot_engine_api::{
    CallBudget, HotEngineError, PluginConfig, PluginId, Result, DEFAULT_MAX_CALL_DURATION_MS,
};

pub use hot_engine_core::CallOutcome;

mod audit;
mod breaker;
mod budget;
mod canary_reload;
mod capability;
mod concurrency;
mod dependency;
mod fuel_budget;
mod latency;
mod resource_quota;
mod signature;
mod rollout;
mod state_restore;
mod recovery;
mod recovery_plan;
mod recovery_run;
mod diagnostics;
mod health;
mod lifecycle;
mod stats;
mod guard;
mod retry;
mod limiter;
mod call_request;
mod audit_query;
mod quota;
mod options;
mod metrics_export;
mod catalog;
mod upgrade;
mod inventory;

pub use audit::{AuditLog, EngineEvent, EngineEventKind, DEFAULT_AUDIT_CAPACITY};
pub use budget::BudgetStore;
pub use concurrency::{
    ConcurrencyPermit, ConcurrencyRegistry, DEFAULT_MAX_CONCURRENCY,
};
pub use fuel_budget::{
    detect_anomaly, detect_anomaly_default, plugin_id_of, recommend_all, recommend_all_valid,
    recommend_fuel, recommend_fuel_default, validate_recommendation, FuelAnomaly,
    FuelRecommendation, DEFAULT_FUEL_ANOMALY_FACTOR, DEFAULT_FUEL_HEADROOM,
};
pub use canary_reload::{validate_plugin_id as validate_canary_plugin_id, CanaryReloader};
pub use capability::{
    validate_function_name, validate_plugin_id as validate_capability_plugin_id, CapabilityRegistry,
    CapabilitySet, CAPABILITY_HEADER, MAX_CAPABILITY_FUNCTION_LEN, MAX_CAPABILITY_PLUGIN_ID_LEN,
    WILDCARD,
};
pub use dependency::{DependencyGraph, MAX_DEPENDENCIES};
pub use latency::{LatencySnapshot, LatencyTracker, DEFAULT_LATENCY_SAMPLES};
pub use resource_quota::{
    PluginResourceQuota, ResourceQuotaRegistry, DEFAULT_PLUGIN_INSTANCES,
    DEFAULT_PLUGIN_MEMORY_BYTES, DEFAULT_PLUGIN_OUTPUT_BYTES,
};
pub use signature::{
    hmac_sha256, sha256, sign, sign_file, to_hex, validate_secret, validate_signature,
    verify_file, verify_signature, SignatureStore, MIN_SECRET_LEN, SIGNATURE_HEADER,
    SIGNATURE_HEX_LEN,
};
pub use rollout::{
    RolloutConfig, RolloutRegistry, RolloutSession, RolloutStage, DEFAULT_OBSERVATION_WINDOW,
    DEFAULT_ROLLBACK_FAILURE_RATE, DEFAULT_ROLLOUT_PERCENT,
};
pub use state_restore::{EngineState, PluginState, ENGINE_STATE_HEADER};
pub use recovery::{
    RollbackStack, VersionRecord, DEFAULT_ROLLBACK_DEPTH, MAX_ROLLBACK_DEPTH,
};
pub use recovery_plan::{
    RecoveryEntry, RecoveryPlan, RecoveryPlanner, RecoverySkip,
};
pub use recovery_run::{RecoveryFailure, RecoveryReport};
pub use breaker::{
    BreakerConfig, BreakerSnapshot, BreakerState, CircuitBreaker, PluginBreakers,
};
pub use diagnostics::{DiagnosticsReport, DEFAULT_RECENT_FAILURE_LIMIT};
pub use health::{
    EngineHealthReport, HealthEvaluator, HealthThresholds, PluginHealth, PluginHealthReport,
};
pub use lifecycle::{LifecycleTracker, PluginLifecycleRecord};
pub use stats::{CallStatsSnapshot, EngineStats};
pub use guard::{
    fingerprint_of, WasmFileGuard, WasmFileInfo, DEFAULT_MAX_WASM_BYTES, WASM_MAGIC,
    WASM_VERSION_1,
};
pub use retry::{
    RetryPolicy, DEFAULT_BASE_DELAY_MS, DEFAULT_MAX_ATTEMPTS, DEFAULT_MAX_DELAY_MS,
};
pub use limiter::{PluginRateLimiters, RateLimit, TokenBucket};
pub use call_request::{
    CallLimits, CallRequest, DEFAULT_MAX_INPUT_BYTES, MAX_FUNCTION_NAME_LEN,
};
pub use audit_query::AuditQuery;
pub use quota::{PluginQuota, QuotaSnapshot, QuotaTracker, QuotaUsage};
pub use options::EngineOptions;
pub use metrics_export::{escape_csv, MetricsExporter, CSV_HEADER};
pub use catalog::{
    parse_version, split_name, CatalogEntry, CatalogReport, CatalogSkip, WasmCatalog,
};
pub use upgrade::{
    classify, decide, UpgradeDecision, UpgradeLevel, UpgradePolicy, UpgradeRejectReason,
};
pub use inventory::{
    validate_plugin_id, InventoryEntry, PluginInventory, INVENTORY_HEADER,
};

// --------------------------------------------------
// HotEngine
// --------------------------------------------------

/// Hot Engine 对外统一入口。
///
/// 一个 HotEngine 可以管理多个独立插件。
///
/// 每个插件拥有独立的 Generation 生命周期，支持：
///
/// - 插件加载
/// - 插件函数调用
/// - 插件热更新
/// - 插件卸载
///
/// # Example
///
/// ```no_run
/// use hot_engine::{HotEngine, PluginConfig, PluginId};
///
/// # async fn example() -> hot_engine::Result<()> {
/// let engine = HotEngine::new();
///
/// let plugin_id = PluginId::new("plugin-a");
///
/// let config = PluginConfig::new(
///     "plugin-a",
///     "plugin.wasm",
/// );
///
/// engine.load_plugin(plugin_id.clone(), config).await?;
///
/// let output = engine
///     .call(&plugin_id, "health_check", vec![])
///     .await?;
///
/// println!("{:?}", output);
/// # Ok(())
/// # }
/// ```
pub struct HotEngine {
    pub(crate) registry: PluginRegistry,
    pub(crate) stats: EngineStats,
    pub(crate) audit: AuditLog,
    pub(crate) breakers: PluginBreakers,
    pub(crate) health: HealthEvaluator,
    pub(crate) lifecycle: LifecycleTracker,
    pub(crate) budget: BudgetStore,
    pub(crate) history: RollbackStack,
}

impl HotEngine {
    /// 创建 HotEngine。
    pub fn new() -> Self {
        let runtime = Arc::new(ExtismPluginRuntime::new());
        let registry = PluginRegistry::new(runtime);

        Self {
            registry,
            stats: EngineStats::new(),
            audit: AuditLog::default(),
            breakers: PluginBreakers::default(),
            health: HealthEvaluator::default(),
            lifecycle: LifecycleTracker::new(),
            budget: BudgetStore::new(),
            history: RollbackStack::new(),
        }
    }

    /// 注册并加载插件。
    pub async fn load_plugin(&self, plugin_id: PluginId, config: PluginConfig) -> Result<()> {
        if let Err(error) = config.validate() {
            self.audit
                .record(EngineEventKind::Load, &plugin_id, Some(error.to_string()));

            return Err(error);
        }

        let result = self
            .registry
            .load_plugin(plugin_id.clone(), config.clone())
            .await
            .map_err(map_registry_error);

        match &result {
            Ok(_) => {
                self.lifecycle.on_load(&plugin_id, &config);
                self.remember_loaded(&plugin_id, &config);
                self.audit.record(EngineEventKind::Load, &plugin_id, None);
            }
            Err(error) => self.audit.record(
                EngineEventKind::Load,
                &plugin_id,
                Some(error.to_string()),
            ),
        }

        result
    }

    /// 热更新指定插件。
    pub async fn reload_plugin(
        &self,
        plugin_id: &PluginId,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
    ) -> Result<()> {
        if let Err(error) = config.validate() {
            self.audit
                .record(EngineEventKind::Reload, plugin_id, Some(error.to_string()));

            return Err(error);
        }

        let result = self
            .registry
            .reload_plugin(
                plugin_id,
                config.clone(),
                health_check_function,
                health_check_input,
            )
            .await
            .map_err(map_registry_error);

        match &result {
            Ok(_) => {
                self.lifecycle.on_reload(plugin_id, &config);
                self.remember_loaded(plugin_id, &config);
                self.audit.record(EngineEventKind::Reload, plugin_id, None);
            }
            Err(error) => self.audit.record(
                EngineEventKind::Reload,
                plugin_id,
                Some(error.to_string()),
            ),
        }

        result
    }

    /// 卸载指定插件。
    pub async fn unload_plugin(&self, plugin_id: &PluginId) -> Result<()> {
        let result = self
            .registry
            .unload_plugin(plugin_id)
            .await
            .map_err(map_registry_error);

        match &result {
            Ok(_) => self.audit.record(EngineEventKind::Unload, plugin_id, None),
            Err(error) => self.audit.record(
                EngineEventKind::Unload,
                plugin_id,
                Some(error.to_string()),
            ),
        }

        if result.is_ok() {
            self.stats.remove(plugin_id);
            self.breakers.remove(plugin_id);
            self.lifecycle.on_unload(plugin_id);
        }

        result
    }

    /// 判断插件 Worker 是否因连续超时被判定为不可继续使用。
    pub async fn is_worker_poisoned(&self, plugin_id: &PluginId) -> Result<bool> {
        self.registry
            .is_poisoned(plugin_id)
            .await
            .map_err(map_registry_error)
    }

    /// 重建插件 Worker。
    ///
    /// 用于 Worker 被判定为 poisoned 后恢复：用同一份配置重新加载，
    /// 旧 Generation 被替换，在途请求继续使用旧版本直至结束。
    pub async fn rebuild_plugin(
        &self,
        plugin_id: &PluginId,
        config: PluginConfig,
    ) -> Result<()> {
        let result = self
            .registry
            .rebuild_plugin(plugin_id, config)
            .await
            .map_err(map_registry_error);

        if result.is_ok() {
            self.audit.record(
                EngineEventKind::Call,
                plugin_id,
                Some("rebuild".to_string()),
            );
        }

        result
    }

    /// 调用指定插件的函数。
    pub async fn call(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let started = Instant::now();
        let function = function.into();

        if let Err(error) = self.breakers.allow(plugin_id) {
            self.audit.record(
                EngineEventKind::CallFailed,
                plugin_id,
                Some(format!("{function}: {error}")),
            );

            return Err(error);
        }

        let budget = self.budget.resolve(plugin_id);

        let result = self
            .registry
            .call_with_budget(plugin_id, function.clone(), input, &budget)
            .await
            .map_err(map_registry_error);

        match &result {
            Ok(_) => {
                self.breakers.record_success(plugin_id);
                self.stats.record_success(plugin_id, started.elapsed());
                self.audit.record(EngineEventKind::Call, plugin_id, Some(function));
            }
            Err(error) => {
                self.breakers.record_failure(plugin_id);
                self.stats
                    .record_failure(plugin_id, started.elapsed(), error.to_string());
                self.audit.record(
                    EngineEventKind::CallFailed,
                    plugin_id,
                    Some(format!("{function}: {error}")),
                );
            }
        }

        result
    }

    /// 判断插件是否已注册。
    pub async fn contains(&self, plugin_id: &PluginId) -> bool {
        self.registry.contains(plugin_id).await
    }

    /// 获取已注册插件数量。
    pub async fn len(&self) -> usize {
        self.registry.len().await
    }

    /// 判断是否没有注册插件。
    pub async fn is_empty(&self) -> bool {
        self.registry.is_empty().await
    }

    /// 获取调用统计视图。
    pub fn stats(&self) -> &EngineStats {
        &self.stats
    }

    /// 获取操作审计视图。
    pub fn audit(&self) -> &AuditLog {
        &self.audit
    }

    /// 获取熔断器视图。
    pub fn breakers(&self) -> &PluginBreakers {
        &self.breakers
    }

    /// 获取健康评估器视图。
    pub fn health_evaluator(&self) -> &HealthEvaluator {
        &self.health
    }

    /// 生成引擎级健康报告。
    pub fn health_report(&self) -> EngineHealthReport {
        self.health
            .evaluate_engine(&self.stats, &self.breakers, &self.audit)
    }

    /// 获取插件生命周期视图。
    pub fn lifecycle(&self) -> &LifecycleTracker {
        &self.lifecycle
    }
}

impl Default for HotEngine {
    fn default() -> Self {
        Self::new()
    }
}

// --------------------------------------------------
// Error Mapping
// --------------------------------------------------

/// 将 Registry 错误映射为公共 API 错误。
fn map_registry_error(error: PluginRegistryError) -> HotEngineError {
    match error {
        PluginRegistryError::AlreadyExists(plugin_id) => HotEngineError::AlreadyExists(plugin_id),

        PluginRegistryError::NotFound(plugin_id) => HotEngineError::NotFound(plugin_id),

        PluginRegistryError::PluginManager(error) => map_plugin_error(error),
    }
}

/// 将 PluginManager 错误映射为公共 API 错误。
fn map_plugin_error(error: PluginManagerError) -> HotEngineError {
    match error {
        PluginManagerError::Runtime(error) => HotEngineError::Runtime(error.to_string()),

        PluginManagerError::HealthCheck(message) => HotEngineError::HealthCheck(message),

        PluginManagerError::Activation(message) => HotEngineError::Internal(message),

        PluginManagerError::NotLoaded => {
            HotEngineError::NotLoaded("plugin has no active generation".to_string())
        }

        PluginManagerError::Unload(message) => HotEngineError::Unload(message),
    }
}

mod alert;
mod idempotency;
mod ini;
mod plugin_locks;
mod trace;
mod trust;
mod window;

pub use alert::{Alert, AlertEngine, AlertRule, AlertSeverity};
pub use idempotency::{
    compose_key, IdempotencyCache, DEFAULT_IDEMPOTENCY_CAPACITY, DEFAULT_IDEMPOTENCY_TTL_SECONDS,
    MAX_IDEMPOTENCY_KEY_LEN,
};
pub use ini::{IniDocument, IniSection, DEFAULT_SECTION, MAX_INI_BYTES};
pub use plugin_locks::PluginLocks;
pub use trace::{
    now_epoch_millis, SpanOutcome, SpanRecord, TraceContext, TraceGenerator, TraceId, TraceLog,
    DEFAULT_TRACE_CAPACITY,
};
pub use trust::{TrustRecord, TrustStore, MAX_TRUST_PLUGIN_ID_LEN, TRUST_HEADER};
pub use window::{
    PluginWindows, SlidingWindow, WindowSnapshot, WindowedCounter, DEFAULT_MAX_SAMPLES,
    DEFAULT_WINDOW_SECONDS,
};

mod bloom;
mod canary;
mod clock;
mod env_config;
mod fsx;
mod version_set;

pub use bloom::BloomFilter;
pub use canary::{
    CanaryEntry, CanaryPolicy, CanaryRegistry, DEFAULT_CANARY_SALT, MAX_CANARY_PLUGIN_ID_LEN,
};
pub use clock::{
    age_text, duration_text, parse_rfc3339, rfc3339, rfc3339_now, unix_millis, unix_seconds,
};
pub use env_config::{EnvConfig, DEFAULT_ENV_PREFIX};
pub use fsx::{
    atomic_write, ensure_dir, ensure_parent_dir, exists, file_size, is_dir, read_limited,
    read_text_limited, remove_if_exists, DEFAULT_MAX_READ_BYTES,
};
pub use version_set::{Comparator, Version, VersionConstraint, VersionRange};

mod audit_export;
mod metrics_compare;
mod pipeline;

pub use audit_export::{escape_json, AuditExporter};
pub use metrics_compare::{MetricDelta, MetricsComparison};
pub use pipeline::{GateDecision, LoadGate};

mod fs_watch;
mod retry_queue;
mod text_table;

pub use fs_watch::{FileChange, FileStamp, FileWatcher};
pub use retry_queue::{RetryEntry, RetryQueue, RetryQueueConfig};
pub use text_table::{TextTable, DEFAULT_COLUMN_WIDTH};

mod redact;
mod text_util;

pub use redact::{
    redact_input, redact_path, redact_secret, RedactionPolicy, DEFAULT_KEEP_PREFIX,
    DEFAULT_KEEP_SUFFIX, DEFAULT_PREVIEW_CHARS, MASK_TEXT,
};
pub use text_util::{
    bytes_text, duration_ms_text, indent, join_limited, one_line, percent_text, plural,
    truncate_chars,
};

mod json_builder;

pub use json_builder::{json_array, json_lines, JsonObject, JsonValue};
