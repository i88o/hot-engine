# hot-engine 功能文档

本文档描述 `hot-engine` facade crate（`crates/hot-engine`）提供的全部公开能力。所有 API 均不引入第三方依赖，仅使用 `std`，并通过 `hot-engine-api` 的错误类型统一返回 `Result<T>`。

## 目录

1. [总体结构](#1-总体结构)
2. [核心生命周期 API](#2-核心生命周期-api)
3. [运行时观测](#3-运行时观测)
4. [稳定性治理](#4-稳定性治理)
5. [安全与校验](#5-安全与校验)
6. [配置与持久化](#6-配置与持久化)
7. [文件与调度](#7-文件与调度)
8. [算法与工具](#8-算法与工具)
9. [错误模型](#9-错误模型)
10. [典型使用流程](#10-典型使用流程)
11. [执行预算与恢复](#11-执行预算与恢复)

---

## 1. 总体结构

`hot-engine` 是一个 WebAssembly 插件热更新引擎的 facade。它组合三个下层 crate：

| crate | 职责 |
| --- | --- |
| `hot-engine-api` | 公共类型：`PluginId`、`PluginConfig`、`HotEngineError`、`Result` |
| `hot-engine-core` | 插件注册表与代际管理（`PluginRegistry`） |
| `hot-engine-runtime` | wasmi 0.44 运行时（`ExtismPluginRuntime`） |

facade 暴露一个引擎对象与一组可独立使用的治理模块：

```rust
use hot_engine::HotEngine;
use std::path::Path;

# async fn demo() -> hot_engine::Result<()> {
let engine = HotEngine::new();
engine.load_plugin("coupon", Path::new("plugins/coupon-1.0.0.wasm")).await?;
let output = engine.call("coupon", "apply", b"{\"amount\":100}").await?;
engine.reload_plugin("coupon", Path::new("plugins/coupon-1.0.1.wasm")).await?;
engine.unload_plugin("coupon").await?;
# Ok(())
# }
```

引擎对象内部维护以下可选子系统，全部可独立查询：

| 字段 | 类型 | 作用 |
| --- | --- | --- |
| `registry` | `PluginRegistry` | 插件注册与代际切换 |
| `stats` | `EngineStats` | 调用统计 |
| `audit` | `AuditLog` | 事件审计 |
| `breakers` | `PluginBreakers` | 熔断 |
| `health` | `HealthEvaluator` | 健康评估 |
| `lifecycle` | `LifecycleTracker` | 生命周期记录 |

---

## 2. 核心生命周期 API

### 2.1 `HotEngine`

| 方法 | 签名 | 说明 |
| --- | --- | --- |
| `new` | `fn new() -> HotEngine` | 创建空引擎 |
| `load_plugin` | `async fn load_plugin(&self, plugin_id: &str, wasm_path: &Path) -> Result<()>` | 加载插件；先做配置校验，再写入注册表 |
| `reload_plugin` | `async fn reload_plugin(&self, plugin_id: &str, wasm_path: &Path) -> Result<()>` | 热更新；新代际加载成功后替换旧代际 |
| `unload_plugin` | `async fn unload_plugin(&self, plugin_id: &str) -> Result<()>` | 卸载并清理统计、熔断、生命周期记录 |
| `call` | `async fn call(&self, plugin_id: &str, function: &str, input: &[u8]) -> Result<Vec<u8>>` | 调用插件函数；经过熔断判定与统计记录 |
| `contains` | `fn contains(&self, plugin_id: &str) -> bool` | 是否已加载 |
| `count` | `fn count(&self) -> usize` | 已加载插件数量 |

### 2.2 `PluginConfig`

```rust
pub struct PluginConfig {
    pub name: String,
    pub wasm_path: PathBuf,
}
```

| 方法 | 说明 |
| --- | --- |
| `validate(&self) -> Result<()>` | 名称非空、不超过 128 字节、不含控制字符；路径非空、含文件名、扩展名为 `.wasm` |
| `is_valid(&self) -> bool` | 校验结果的布尔形式 |
| `normalized_name(&self) -> &str` | 去除首尾空白后的名称 |

`load_plugin` / `reload_plugin` 内部会构造 `PluginConfig` 并校验，失败时直接返回 `HotEngineError::Configuration`，且写入审计日志。

### 2.3 `PluginId`

`PluginId` 实现 `Clone`、`Eq`、`Hash`、`Ord`、`Display`，并提供：

| 方法 | 说明 |
| --- | --- |
| `new(impl Into<String>) -> Self` | 构造 |
| `as_str(&self) -> &str` | 借用内部字符串 |
| `into_string(self) -> String` | 取出内部字符串 |

支持 `From<String>` 与 `From<&str>`。

---

## 3. 运行时观测

### 3.1 调用统计 `stats`

```rust
pub struct CallStatsSnapshot {
    pub plugin_id: String,
    pub total_calls: u64,
    pub successful_calls: u64,
    pub failed_calls: u64,
    pub total_duration: Duration,
    pub last_call_at: Option<SystemTime>,
    pub last_error: Option<String>,
}
```

| 方法 | 返回 | 说明 |
| --- | --- | --- |
| `failure_rate()` | `f64` | 失败数 / 总调用数，无调用时为 0 |
| `average_duration()` | `Option<Duration>` | 平均耗时，无调用时为 `None` |
| `is_healthy(max_failure_rate)` | `bool` | 失败率不超过阈值即健康 |

`EngineStats` 为每插件统计表，方法：`record_success`、`record_failure`、`snapshot`、`snapshots`、`reset`、`reset_all`、`remove`、`tracked_plugins`。

引擎入口：`engine.stats()`。

### 3.2 审计日志 `audit`

```rust
pub enum EngineEventKind { Load, Reload, Unload, Call, CallFailed }
pub struct EngineEvent {
    pub sequence: u64,
    pub kind: EngineEventKind,
    pub plugin_id: String,
    pub detail: Option<String>,
    pub at: SystemTime,
}
```

`AuditLog` 是容量受限的环形缓冲（默认 512，`DEFAULT_AUDIT_CAPACITY`）：

| 方法 | 说明 |
| --- | --- |
| `new(capacity)` | 指定容量 |
| `record(kind, plugin_id, detail)` | 写入事件，序号单调递增 |
| `recent(limit)` | 最近 N 条 |
| `for_plugin(plugin_id)` | 按插件过滤 |
| `failures()` | 仅失败事件 |
| `len` / `is_empty` / `last_sequence` / `clear` | 状态查询 |

`EngineEventKind::as_str()` 返回小写名称，`is_failure()` 判断是否为 `CallFailed`。`EngineEvent::summary()` 返回一行摘要。

引擎入口：`engine.audit()`。

### 3.3 审计查询 `audit_query`

```rust
let query = AuditQuery::new()
    .plugin("coupon")
    .failures_only()
    .limit(20);

let events = engine.query_audit(&query);
```

构建方法：`new`、`kind`、`kinds`、`plugin`、`since(SystemTime)`、`limit`、`failures_only`。`matches(&event)` 单条判定，`apply(&events)` 批量过滤（保留最后 `limit` 条）。

### 3.4 审计导出 `audit_export`

```rust
let exporter = AuditExporter::new();          // 含 detail
let jsonl = exporter.to_jsonl(&events);
let json_array = exporter.to_json_array(&events);
let csv = exporter.to_csv(&events);
let line = exporter.summary_line(&events);
```

`AuditExporter::without_detail()` 生成不含 detail 字段的输出。辅助函数：`escape_json`、`escape_csv`。

### 3.5 指标导出 `metrics_export`

```rust
let exporter = MetricsExporter::new();
let csv = exporter.to_csv(&engine.stats().snapshots());
let csv2 = exporter.from_stats(engine.stats());
```

列固定为 `plugin_id,total_calls,successful_calls,failed_calls,failure_rate,avg_duration_ms,total_duration_ms,last_error`（`CSV_HEADER`）。`without_header()` 关闭表头。

### 3.6 指标对比 `metrics_compare`

```rust
let before = engine.stats().snapshots();
// ... 运行一段时间或热更新后
let after = engine.stats().snapshots();

let comparison = MetricsComparison::compare(&before, &after);
let regressions = comparison.regressions(0.05);   // 失败率上升超过 5 个百分点
assert!(!comparison.has_regressions(0.05));
```

`MetricDelta` 提供 `calls_delta`、`failures_delta`、`failure_rate_delta`、`duration_delta_ms`、`is_regression(threshold)`、`is_improvement(threshold)`、`to_text`。`MetricsComparison` 还记录 `added` 与 `removed` 插件。

### 3.7 滑动窗口 `window`

```rust
let windows = PluginWindows::with_default_window()?;   // 60 秒
windows.record_success(&plugin_id)?;
windows.record_failure(&plugin_id)?;

if let Some(snapshot) = windows.snapshot(&plugin_id) {
    println!("{:.3} calls/s", snapshot.calls_per_second);
}
```

| 类型 | 说明 |
| --- | --- |
| `SlidingWindow` | 单窗口时间戳队列，`record` / `prune` / `count` / `rate_per_second` / `clear` |
| `WindowedCounter` | 调用与失败双窗口，`record_success` / `record_failure` / `call_count` / `failure_count` / `failure_rate` / `calls_per_second` |
| `WindowSnapshot` | `calls`、`failures`、`failure_rate`、`calls_per_second`，含 `is_idle`、`is_burst(max_per_second)` |
| `PluginWindows` | 按插件维护 `WindowedCounter`，`record_success` / `record_failure` / `snapshot` / `snapshots` / `reset` / `remove` / `tracked` |

默认常量：`DEFAULT_WINDOW_SECONDS = 60`、`DEFAULT_MAX_SAMPLES = 8192`。

### 3.8 追踪 `trace`

```rust
let generator = TraceGenerator::new();
let context = TraceContext::new(generator.next_id(), "coupon", "apply")?;

// 调用完成后
log.record_success(&context);
// 或
log.record_failure(&context, "plugin returned 500");
```

| 类型 | 说明 |
| --- | --- |
| `TraceId` | `from_raw` / `as_u64` / `is_zero`，`Display` 输出 `trc-0000000000000001` |
| `TraceGenerator` | `new` / `with_seed` / `next_id` / `current` |
| `TraceContext` | `new` 校验插件名与函数名非空；`trace_id` / `plugin_id` / `function` / `elapsed` / `started_at` / `to_text` |
| `SpanOutcome` | `Success` / `Failure`，`as_str` / `is_failure` |
| `SpanRecord` | 单次调用结果，含 `duration`、`error`、`finished_at`、`to_text` |
| `TraceLog` | `new(capacity)` / `with_default_capacity()`（256）/ `record` / `record_success` / `record_failure` / `recent(limit)` / `failures` / `for_plugin` / `len` / `clear` |

辅助函数：`now_epoch_millis()`。

### 3.9 诊断报告 `diagnostics`

```rust
let report = engine.diagnostics();
println!("{}", report.to_text());
println!("healthy = {}", report.is_healthy());
```

`DiagnosticsReport` 聚合：生成时间、插件数量、`EngineHealthReport`、熔断快照、生命周期记录、最近失败事件（默认上限 `DEFAULT_RECENT_FAILURE_LIMIT = 20`）。

### 3.10 文本表格 `text_table`

```rust
let mut table = TextTable::new(vec!["plugin".into(), "calls".into(), "failures".into()])?;
table.push_row_of(&["coupon", "120", "3"])?;
println!("{}", table.to_text());
```

`push_row` 校验列数一致；`with_column_width(n)` 设置单列最大显示宽度（默认 48，超出以 `...` 截断）；`to_text` 输出对齐表格与分隔线。

---

## 4. 稳定性治理

### 4.1 熔断 `breaker`

```rust
let config = BreakerConfig::default();   // 默认 enabled = false
let breakers = PluginBreakers::new(config);
```

| 类型 | 关键 API |
| --- | --- |
| `BreakerState` | `Closed` / `Open` / `HalfOpen`，`as_str` / `is_open` |
| `BreakerConfig` | 字段 `enabled`、`failure_threshold`、`success_threshold`、`open_duration`；`disabled()`、`validate()`；默认 `false / 5 / 2 / 30s` |
| `CircuitBreaker` | `allow` / `record_success` / `record_failure` / `reset` / `trips` / `rejects` / `snapshot` |
| `PluginBreakers` | `configure` / `breaker` / `allow` / `record_success` / `record_failure` / `reset` / `remove` / `snapshots` / `open_count` |
| `BreakerSnapshot` | `plugin_id`、`state`、`consecutive_failures`、`consecutive_successes`、`trips`、`rejects`、`opened_at` |

状态机：`Closed` →（连续失败达到阈值）→ `Open` →（冷却期结束）→ `HalfOpen` →（成功达到阈值）→ `Closed`；`HalfOpen` 再次失败立即回到 `Open`。

熔断打开时 `engine.call` 返回 `HotEngineError::Internal("circuit breaker open for plugin '...'")`。

引擎入口：`engine.breakers()`。

### 4.2 健康评估 `health`

```rust
pub enum PluginHealth { Healthy, Degraded, Failing, Tripped }
```

| 类型 | 说明 |
| --- | --- |
| `HealthThresholds` | `degraded_failure_rate`（默认 0.1）、`failing_failure_rate`（0.5）、`min_samples`（10） |
| `HealthEvaluator` | `new(thresholds)`、`evaluate(stats, breaker, plugin_id, last_seq)`、`evaluate_engine(stats, breakers, audit)` |
| `PluginHealthReport` | 插件健康、调用数、失败数、失败率、平均耗时、熔断状态、最近错误、最近事件序号 |
| `EngineHealthReport` | `plugins`、`is_healthy()`、`count()`、`worst()`、`plugin(id)` |

判定优先级：熔断打开 → `Tripped`；样本不足 `min_samples` → `Healthy`；失败率 ≥ `failing_failure_rate` → `Failing`；≥ `degraded_failure_rate` → `Degraded`。

引擎入口：`engine.health_evaluator()`、`engine.health_report()`。

### 4.3 告警 `alert`

```rust
let mut alerts = AlertEngine::default_rules()?;
alerts.add_rule(
    AlertRule::new("slow_apply")?
        .with_severity(AlertSeverity::Critical)
        .with_min_calls(5)
        .with_average_duration(Duration::from_millis(800))?,
)?;

let fired = alerts.evaluate(&engine.stats().snapshots(), &engine.breakers().snapshots());
```

| 类型 | 说明 |
| --- | --- |
| `AlertSeverity` | `Info` / `Warning` / `Critical`，可排序，`as_str` |
| `Alert` | `rule`、`plugin_id`、`severity`、`message`、`describe()` |
| `AlertRule` | `new(name)`、`with_severity`、`with_min_calls`、`with_failure_rate(f64)`、`with_average_duration(Duration)`、`with_breaker_open_only`、`validate`、`evaluate` |
| `AlertEngine` | `new`、`default_rules()`、`add_rule`、`remove_rule`、`rules`、`rule_count`、`evaluate`、`has_critical` |

`default_rules()` 内置四条规则：`high_failure_rate`（≥0.5，Critical）、`degraded_failure_rate`（≥0.1，Warning）、`slow_calls`（平均 ≥500ms，Warning）、`breaker_open`（熔断打开，Critical）。

规则名重复、阈值为空、阈值越界均返回 `Configuration` 错误。评估结果按严重度降序、插件名升序排序。

### 4.4 重试策略 `retry`

```rust
let policy = RetryPolicy::new(3, Duration::from_millis(100), Duration::from_secs(5))?;
for attempt in 1..=3 {
    match engine.call("coupon", "apply", input).await {
        Ok(output) => break,
        Err(error) => {
            if let Some(delay) = policy.delay_for(attempt) {
                // 等待 delay 后重试
            }
        }
    }
}
```

| 方法 | 说明 |
| --- | --- |
| `new(max_attempts, base_delay, max_delay)` | 校验 `max_attempts > 0` 且 `max_delay >= base_delay` |
| `with_multiplier(u32)` | 设置指数倍数（默认 2） |
| `delay_for(attempt)` | 第 N 次尝试的退避时长，超过上限返回 `max_delay` |
| `attempts_exhausted(attempt)` | 是否已达上限 |
| `is_retryable(&error)` | `Runtime` / `HealthCheck` / `NotLoaded` / `Unload` / `Internal` 可重试；`NotFound` / `AlreadyExists` / `Configuration` 不可 |
| `should_retry(attempt, &error)` | 组合判定 |

### 4.5 延迟重试队列 `retry_queue`

```rust
let queue = RetryQueue::with_defaults();   // 3 次，100ms 起，上限 5s
let delay = queue.schedule("coupon:apply", Some("timeout".into()))?;   // Some(200ms)

for entry in queue.due() {
    // 到期项
    queue.complete(&entry.key);
}
```

`RetryQueueConfig::new(max_attempts, base_delay, max_delay, multiplier)` 自带校验；`RetryQueue` 提供 `schedule`（返回下次延迟，次数耗尽返回 `Ok(None)` 并移除）、`due`、`entry`、`complete`、`pending`、`keys`、`clear`、`to_text`。

### 4.6 幂等 `idempotency`

```rust
let cache = IdempotencyCache::with_defaults();   // 1024 项，300 秒
let key = compose_key("coupon", "apply", fingerprint)?;

if cache.try_acquire(key.clone())? {
    // 首次执行
} else {
    // 重复请求，直接返回上次结果
}
```

| 方法 | 说明 |
| --- | --- |
| `new(capacity, ttl)` | 校验容量与 TTL 均大于 0 |
| `try_acquire(key)` | 首次返回 `Ok(true)`，重复返回 `Ok(false)` |
| `ensure_unique(key)` | 重复时返回 `Internal` 错误 |
| `contains` / `release` / `len` / `prune` / `clear` | 状态操作 |

键校验：非空、不超过 256 字节、不含控制字符。`compose_key(plugin_id, function, input_hash)` 生成 `plugin:function:hex` 形式键。

### 4.7 限流 `limiter`

```rust
let limiters = PluginRateLimiters::new(RateLimit::new(100, 50)?);
if limiters.try_acquire(&plugin_id)? {
    // 放行
}
```

| 类型 | 说明 |
| --- | --- |
| `RateLimit` | `capacity`（桶容量）、`refill_per_second`（每秒补充），`new(capacity, refill)`、`refill_interval()` |
| `TokenBucket` | `try_acquire` / `try_acquire_n` / `available` / `reset` / `refill` |
| `PluginRateLimiters` | `configure` / `bucket` / `try_acquire` / `available` / `reset` / `remove` / `tracked` |

### 4.8 配额 `quota`

```rust
let tracker = QuotaTracker::new(PluginQuota::new(10_000, 100)?);
tracker.check(&plugin_id)?;
tracker.record_call(&plugin_id);
tracker.record_failure(&plugin_id);
```

`PluginQuota::new(max_calls, max_failures)` 要求不同时为 0 且 `max_failures <= max_calls`；`unlimited()`、`validate()`、`is_unlimited()`。超限时 `check` 返回 `Internal("call quota exhausted for plugin '...' (used/limit)")`。`snapshots()` 输出 `QuotaSnapshot { plugin_id, usage, exhausted }`。

### 4.9 灰度 `canary`

```rust
let registry = CanaryRegistry::with_default_percent(10)?;
registry.set_percent("coupon", 50)?;

if registry.admits("coupon") {
    // 该实例走新版本
}
```

`CanaryPolicy` 使用稳定哈希（插件名 + salt 的 FNV-1a，对 100 取模）分桶，`bucket()` 返回 0–99，`admits()` 判定 `bucket < percent`。`percent = 0` 全关，`100` 全开。`CanaryRegistry` 支持全局默认比例与按插件覆盖，`entry` / `entries` / `to_text` 输出分桶明细。

### 4.10 每插件门闩 `plugin_locks`

```rust
let locks = PluginLocks::new();

locks.with_read(&plugin_id, || {
    // 读临界区
})?;

locks.with_write(&plugin_id, || {
    // 写临界区（同插件串行）
})?;
```

按 `PluginId` 懒创建 `RwLock`，`with_read` / `with_write` 接受闭包并返回其结果；`contains` / `remove` / `clear` / `tracked` 管理门闩集合。

---

## 5. 安全与校验

### 5.1 Wasm 文件预检 `guard`

```rust
let guard = WasmFileGuard::new(64 * 1024 * 1024)?;
let info = guard.validate("plugins/coupon-1.0.1.wasm")?;
println!("{} bytes, fingerprint {:016x}", info.size_bytes, info.fingerprint);
```

| 校验项 | 规则 |
| --- | --- |
| 存在性 | 必须是可读文件 |
| 大小 | 不超过 `max_size_bytes`，默认 `DEFAULT_MAX_WASM_BYTES = 64 MiB` |
| 最小长度 | 至少 8 字节（`HEADER_LEN`） |
| 魔数 | `\0asm`（`WASM_MAGIC`） |
| 版本 | u32 小端等于 1（`WASM_VERSION_1`），`with_any_version()` 可放宽 |

`WasmFileInfo` 字段：`path`、`size_bytes`、`version`、`fingerprint`；方法 `size_kib()`、`is_version_1()`。`fingerprint_of(path)` 计算 FNV-1a 64 位指纹（8 KiB 分块读取）。`ensure_same(&expected, path)` 用于检测文件在加载后是否被替换。

### 5.2 加载门禁 `pipeline`

```rust
let gate = LoadGate::new(WasmFileGuard::new(64 * 1024 * 1024)?)
    .with_trust(Arc::clone(&trust_store))
    .with_version_range(VersionRange::parse(">=1.0.0, <2.0.0")?);

let decision = gate.require("coupon", "plugins/coupon-1.1.0.wasm", Some("1.1.0"))?;
```

`LoadGate::check` 返回 `GateDecision`（不报错），`require` 在不可信或版本越界时返回 `Configuration` 错误。`verify_unchanged(&decision, path)` 复核文件指纹未变化。

`GateDecision` 字段：`plugin_id`、`wasm_path`、`fingerprint`、`size_bytes`、`version`、`trusted`、`version_permitted`，方法 `is_admitted()`、`to_text()`。

### 5.3 信任清单 `trust`

```rust
let store = TrustStore::new();
store.trust("coupon", fingerprint)?;
store.verify("coupon", fingerprint)?;      // 不匹配返回 Configuration
```

| 方法 | 说明 |
| --- | --- |
| `trust` / `trust_with_note` | 登记插件指纹（可附版本与备注），指纹为 0 报错 |
| `verify(plugin_id, fingerprint)` | 未登记或指纹不符返回 `Configuration` |
| `is_trusted` / `get` / `revoke` / `clear` / `entries` / `len` | 状态操作 |
| `to_text` / `parse` | 文本格式持久化，格式 `plugin_id = 0000abcd0000abcd version=1.0.0 note=-` |

插件名校验：非空、不超过 128 字节、不含空白与控制字符。

### 5.4 脱敏 `redact`

```rust
let policy = RedactionPolicy::default();   // 64 字符预览，保留前 12 后 8
policy.preview(&long_text);        // "abc...xyz(4096 chars)"
policy.mask(&secret);              // "***(32 chars)"
policy.preview_bytes(&input);      // "1024 bytes [7b 22 61 6d ...]"

redact_secret("sk-1234567890");    // "sk***90"
redact_path("/a/b/c/very/long/plugin.wasm");
```

`RedactionPolicy::new(preview_chars, keep_prefix, keep_suffix)` 要求 `keep_prefix + keep_suffix < preview_chars`。

### 5.5 指纹去重 `bloom`

```rust
let mut filter = BloomFilter::new(10_000, 0.01)?;
if filter.check_and_insert(&fingerprint_hex) {
    // 首次出现
}
```

`BloomFilter::new(expected_items, false_positive_rate)` 自动计算位宽与哈希数；`with_params(bit_count, hash_count)` 手动指定。方法：`insert`（返回是否有新位被置位）、`contains`、`check_and_insert`、`estimated_false_positive_rate`、`fill_ratio`、`clear`。位宽上限 `8 Mi` 位。

---

## 6. 配置与持久化

### 6.1 统一配置 `options`

```rust
let options = EngineOptions::default();
options.validate()?;
println!("{}", options.to_text());

let strict = EngineOptions::strict()?;
```

`EngineOptions` 聚合六组配置：`breaker`、`retry`、`rate_limit`、`call_limits`、`health`、`max_wasm_bytes`。`strict()` 返回更严格的预设（熔断 3/2/15s、重试 4 次 50ms–2s、限流 200/100、函数名 128 / 输入 2 MiB、健康 0.05/0.2/20）。`validate()` 逐项校验并返回首个错误。`to_text()` 输出多段文本快照。

### 6.2 INI 读写 `ini`

```rust
let mut doc = IniDocument::new();
doc.set("engine", "max_wasm_bytes", "67108864")?;
doc.set("breaker", "enabled", "true")?;

doc.save("hot-engine.ini")?;

let loaded = IniDocument::load("hot-engine.ini")?;
let enabled = loaded.get_bool("breaker", "enabled")?;
let bytes = loaded.get_u64("engine", "max_wasm_bytes")?;
```

| 能力 | 说明 |
| --- | --- |
| 解析 | 支持 `[section]`、`key = value`、`#`/`;` 注释、空行；顶层键归入 `default` 段 |
| 校验 | section/key 非空、不超过 128 字节、不含控制字符与 `=`/`[`/`]`；value 不含换行 |
| 严格性 | 重复 section、重复 key、缺 `]`、缺 `=` 均返回带行号的 `Configuration` 错误 |
| 取值 | `get`、`get_str`、`get_u64`、`get_i64`、`get_f64`、`get_bool`、`get_duration_ms` |
| 写入 | `set`、`section_mut`、`remove_section`、`to_text`、`save` |
| 读取 | `load`（文件上限 `MAX_INI_BYTES = 4 MiB`）、`parse` |

布尔值接受 `true/yes/1/on` 与 `false/no/0/off`。

### 6.3 环境变量配置 `env_config`

```rust
let env = EnvConfig::with_default_prefix()?;   // HOT_ENGINE_*
let max_bytes = env.get_u64_or("MAX_WASM_BYTES", 64 * 1024 * 1024)?;
let breaker_on = env.get_bool_or("BREAKER_ENABLED", false)?;
```

`capture(prefix)` 扫描环境变量并去掉前缀、转小写；`from_pairs` 便于测试。取值方法：`get`、`get_str`、`get_or`、`get_u64`、`get_u64_or`、`get_i64`、`get_f64`、`get_bool`、`get_bool_or`、`get_duration_ms`。

### 6.4 插件清单 `inventory`

```rust
let mut inventory = PluginInventory::new();
inventory.upsert(
    InventoryEntry::new("coupon", "plugins/coupon-1.0.1.wasm")?
        .with_version("1.0.1")
        .with_fingerprint(fingerprint)
        .with_policy(UpgradePolicy::PatchOnly),
)?;

inventory.save("plugins.inventory")?;
let loaded = PluginInventory::load("plugins.inventory")?;
```

文本格式：

```text
# hot-engine inventory v1

[plugin.coupon]
path = plugins/coupon-1.0.1.wasm
version = 1.0.1
fingerprint = 0000abcd0000abcd
enabled = true
policy = patch_only
```

`PluginInventory` 提供 `len`、`get`、`contains`、`iter`、`plugin_ids`、`upsert`、`remove`、`enabled_entries`、`to_text`、`parse`、`save`、`load`。`InventoryEntry` 提供 `new`、`with_version`、`with_fingerprint`、`disabled`、`with_policy`、`validate`。

### 6.5 版本约束 `version_set`

```rust
let range = VersionRange::parse(">=1.0.0, <2.0.0")?;
assert!(range.matches_text("1.4.2")?);
assert!(!range.matches_text("2.0.0")?);

let caret = VersionRange::parse("^1.2.3")?;   // >=1.2.3, <2.0.0
let tilde = VersionRange::parse("~1.2.3")?;   // >=1.2.3, <1.3.0
let any = VersionRange::parse("*")?;
```

| 类型 | 说明 |
| --- | --- |
| `Version` | `new(major, minor, patch)`、`parse`（允许 `1`、`1.2`、`1.2.3`、带 `-prerelease` 后缀）、`bump_major` / `bump_minor` / `bump_patch`、`Display` |
| `Comparator` | `Eq` / `Gt` / `Ge` / `Lt` / `Le`，`as_str`、`parse`、`satisfied_by(Ordering)` |
| `VersionConstraint` | `new`、`matches(&Version)`、`Display` |
| `VersionRange` | `parse`（逗号分隔多条件 AND）、`matches`、`matches_text`、`select_highest(&[Version])`、`to_text`、`is_any` |

### 6.6 升级决策 `upgrade`

```rust
let decision = decide(UpgradePolicy::PatchOnly, "1.0.0", "1.0.3");
match decision {
    UpgradeDecision::Apply { level } => println!("apply {:?}", level),
    UpgradeDecision::Reject { reason } => println!("reject {:?}", reason),
}
```

| 类型 | 说明 |
| --- | --- |
| `UpgradeLevel` | `Patch` / `Minor` / `Major`（可排序） |
| `UpgradePolicy` | `PatchOnly` / `MinorAndPatch` / `All` / `Manual`，`parse` 支持 `patch_only`、`minor_and_patch`、`all`、`manual`，`allows(level)` |
| `UpgradeRejectReason` | `InvalidVersion` / `SameVersion` / `Downgrade` / `NotPermitted` |
| `UpgradeDecision` | `Apply { level }` / `Reject { reason }`，`is_apply` / `level` / `reason` / `describe` |
| `classify(current, candidate)` | 返回 `Result<UpgradeDecision>`，版本非法时报错 |
| `decide(policy, current, candidate)` | 返回 `UpgradeDecision`，非法版本映射为 `Reject { InvalidVersion }` |

### 6.7 目录清单 `catalog`

```rust
let catalog = WasmCatalog::new(guard);
let report = catalog.scan("plugins")?;

for entry in &report.entries {
    println!("{} {} -> {}", entry.plugin_id, entry.version.clone().unwrap_or_default(), entry.file_name);
}

let latest = report.latest("coupon");
```

`scan(dir)` 遍历目录（非递归），跳过非 `.wasm` 与非普通文件，校验失败的文件记入 `skipped`。`scan_strict` 在存在跳过项时返回错误。`split_name("coupon-1.0.1.wasm")` 拆出 `("coupon", Some("1.0.1"))`。`CatalogEntry` 提供 `version_parts()`、`display()`；`CatalogReport` 提供 `is_complete`、`len`、`plugin_ids`、`versions_of`、`latest`。

### 6.8 JSON 构建 `json_builder`

```rust
let mut object = JsonObject::new();
object.set_text("plugin", "coupon")?;
object.set_integer("calls", 120)?;
object.set_float("failure_rate", 0.025)?;
object.set_bool("healthy", true)?;
object.set_array("versions", vec![JsonValue::text("1.0.0"), JsonValue::text("1.0.1")])?;

let text = object.to_json();
let lines = json_lines(&[object.clone()]);
let array = json_array(&[object]);
```

`JsonValue` 变体：`Null`、`Bool`、`Integer`、`Float`、`Text`、`Array`、`Object`，`to_json` 负责转义（非有限浮点输出 `null`）。`JsonObject` 提供 `set` / `set_text` / `set_integer` / `set_float` / `set_bool` / `set_null` / `set_array` / `set_object` / `get` / `remove` / `keys` / `len` / `to_json`。

---

## 7. 文件与调度

### 7.1 文件操作 `fsx`

```rust
fsx::ensure_dir("data")?;
fsx::atomic_write("data/metrics.csv", csv.as_bytes())?;
let text = fsx::read_text_limited("data/metrics.csv", 4 * 1024 * 1024)?;
```

| 函数 | 说明 |
| --- | --- |
| `ensure_dir` / `ensure_parent_dir` | 递归创建目录 |
| `atomic_write` | 写同目录临时文件 → `sync_all` → `rename`，失败时清理临时文件 |
| `read_limited` / `read_text_limited` | 超过 `max_bytes` 直接报错，避免读入超大文件 |
| `remove_if_exists` | 不存在返回 `Ok(false)` |
| `file_size` / `exists` / `is_dir` | 元信息查询 |

默认读取上限：`DEFAULT_MAX_READ_BYTES = 16 MiB`。

### 7.2 文件变化检测 `fs_watch`

```rust
let watcher = FileWatcher::new();
watcher.register("coupon", "plugins/coupon.wasm")?;

for change in watcher.poll()? {
    println!("{}", change.to_text());
}
```

`FileStamp` 记录 `path`、`size_bytes`、`modified_millis`。`FileWatcher` 提供 `register`、`changed(key)`、`refresh(key) -> Result<Option<FileChange>>`、`poll() -> Result<Vec<FileChange>>`、`get`、`contains`、`remove`、`keys`、`tracked`、`clear`。`FileChange` 含 `previous` 与 `current`，`is_new()` 判断首次出现。

### 7.3 时钟 `clock`

```rust
let text = clock::rfc3339_now();              // 2026-12-14T02:05:11.482Z
let time = clock::parse_rfc3339(&text)?;
let age = clock::age_text(time);              // "3m12s ago"
let readable = clock::duration_text(Duration::from_millis(1250));   // "1.250s"
```

| 函数 | 说明 |
| --- | --- |
| `rfc3339(SystemTime)` / `rfc3339_now()` | 输出毫秒精度 UTC 时间 |
| `parse_rfc3339(&str)` | 支持 `Z` 与 `±HH:MM` 偏移、可选小数秒 |
| `unix_seconds` / `unix_millis` | 时间戳换算 |
| `duration_text` / `age_text` | 人类可读时长 |

---

## 8. 算法与工具

### 8.1 文本工具 `text_util`

| 函数 | 说明 |
| --- | --- |
| `truncate_chars(value, max)` | 按字符截断，超出以 `...` 结尾 |
| `one_line(value)` | 压缩所有空白为单空格 |
| `bytes_text(u64)` | `1.50 MiB` / `900 B` |
| `plural(count, singular, plural)` | `1 call` / `3 calls` |
| `join_limited(items, max, sep)` | 超出部分以 `(+N more)` 表示 |
| `indent(text, spaces)` | 逐行缩进，空行保持空 |
| `percent_text(f64)` | `2.50%` |
| `duration_ms_text(u64)` | `120ms` / `1.20s` / `2m5s` |

### 8.2 调用请求校验 `call_request`

```rust
let request = CallRequest::new("coupon", "apply", input)?;
let (plugin_id, function, input) = request.into_parts();
```

`CallLimits { max_function_name_len, max_input_bytes }` 默认 128 字节与 4 MiB。校验：插件名非空、函数名非空且不超过上限、不含控制字符、输入不超过上限。

---

## 9. 错误模型

所有公开 API 返回 `hot_engine::Result<T>`（即 `hot_engine_api::Result<T>`），错误枚举 `HotEngineError`：

| 变体 | 典型来源 |
| --- | --- |
| `NotFound` | 插件不存在 |
| `AlreadyExists` | 重复加载 |
| `Configuration` | 参数校验失败、配置缺失、文件不合法、信任校验失败 |
| `Runtime` | wasmi 执行失败、IO 失败 |
| `HealthCheck` | 健康检查函数失败 |
| `NotLoaded` | 无活跃代际 |
| `Unload` | 卸载失败 |
| `Internal` | 熔断打开、配额耗尽、锁中毒、重复请求 |

约定：可重试性由 `RetryPolicy::is_retryable` 判定；参数类错误一律 `Configuration`；运行期状态错误一律 `Internal`。

---

## 10. 典型使用流程

### 10.1 带门禁与信任的热更新

```rust
use hot_engine::{
    decide, LoadGate, TrustStore, UpgradeDecision, UpgradePolicy, VersionRange, WasmFileGuard,
};
use std::sync::Arc;

let trust = Arc::new(TrustStore::new());
trust.trust("coupon", fingerprint_of_initial_file)?;

let gate = LoadGate::new(WasmFileGuard::new(64 * 1024 * 1024)?)
    .with_trust(Arc::clone(&trust))
    .with_version_range(VersionRange::parse(">=1.0.0, <2.0.0")?);

match decide(UpgradePolicy::MinorAndPatch, "1.0.0", "1.1.0") {
    UpgradeDecision::Apply { .. } => {
        let decision = gate.require("coupon", new_path, Some("1.1.0"))?;
        engine.reload_plugin("coupon", &decision.wasm_path).await?;
        trust.trust("coupon", decision.fingerprint)?;
    }
    UpgradeDecision::Reject { reason } => println!("skip: {}", reason.as_str()),
}
```

### 10.2 运行期巡检

```rust
let report = engine.health_report();
for plugin in &report.plugins {
    println!("{} {} {:.3}", plugin.plugin_id, plugin.health.as_str(), plugin.failure_rate);
}

let alerts = AlertEngine::default_rules()?
    .evaluate(&engine.stats().snapshots(), &engine.breakers().snapshots());

for alert in &alerts {
    println!("{}", alert.describe());
}
```

### 10.3 指标落盘

```rust
let snapshots = engine.stats().snapshots();
let csv = MetricsExporter::new().to_csv(&snapshots);
fsx::atomic_write("reports/metrics.csv", csv.as_bytes())?;

let audit_csv = AuditExporter::new().to_csv(&engine.audit().recent(500));
fsx::atomic_write("reports/audit.csv", audit_csv.as_bytes())?;
```

### 10.4 配置装载

```rust
let env = EnvConfig::with_default_prefix()?;
let file = IniDocument::load("hot-engine.ini").unwrap_or_default();

let max_wasm = env
    .get_u64_or("MAX_WASM_BYTES", 64 * 1024 * 1024)
    .or_else(|_| file.get_u64("engine", "max_wasm_bytes"))?;
```

---

## 11. 执行预算与恢复

### 11.1 单次调用预算（`CallBudget`）

`hot-engine-api` 提供跨语言复用的预算类型，`hot-engine` 重新导出。

| 项 | 说明 |
| --- | --- |
| `max_fuel` | wasmi 指令计量上限，耗尽时解释器直接 trap，能中断死循环 |
| `max_duration` | 墙钟截止时间，超时后调用方立即返回错误 |
| 默认 | 两者都不设置即不限制，行为与旧版本一致 |

```rust
let budget = CallBudget::new().with_fuel(5_000_000)?.with_duration_ms(200)?;
let output = engine.call_with_budget(&plugin, "handle", input, &budget).await?;
```

`fuel` 与时长都必须大于 0，否则返回 `HotEngineError::Configuration`。

### 11.2 预算表（`BudgetStore`）

解析顺序：插件级覆盖 → 引擎默认 → 不限制。

| API | 行为 |
| --- | --- |
| `set_default_budget` | 设置引擎默认预算 |
| `set_plugin_budget` | 设置插件级覆盖 |
| `clear_plugin_budget` | 移除覆盖，返回此前是否存在 |
| `effective_budget` | 查询插件实际生效预算 |
| `budget().to_text()` | 打印全部预算配置 |

`HotEngine::call` 会自动套用预算表解析出的预算；未配置时保持不限制。

### 11.3 超时语义

wasmi 是同步解释器，无法在调用中途按墙钟打断，因此两层防护配合使用：

- 时长预算由调用方侧 `tokio::time::timeout` 实现，超时立即返回 `runtime error: call 'x' exceeded call budget of N ms`；
- 真正让 worker 停下的是 fuel：worker 线程在启动时记录基线 fuel，带 fuel 的调用临时覆盖，调用结束回到基线；
- 同时设置 fuel 与时长才是完整防护：fuel 保证 worker 不会永久占用线程，时长保证调用方不被阻塞。

### 11.4 版本历史（`RollbackStack`）

| API | 说明 |
| --- | --- |
| `push(record)` | 记录一次装载，与最新记录完全相同时不重复入栈 |
| `current` / `previous` | 当前版本 / 上一个可回滚版本 |
| `history` | 从旧到新的完整历史 |
| `depth_of` / `total_records` | 单插件 / 全局记录数 |
| `pop` / `forget` / `clear` | 弹出最新、丢弃单插件、清空 |

容量默认 `DEFAULT_ROLLBACK_DEPTH = 8`，上限 `MAX_ROLLBACK_DEPTH = 64`，超出后淘汰最旧记录。`load_plugin` 与 `reload_plugin` 成功后自动写入历史。

### 11.5 清单恢复（`RecoveryPlanner` / `RecoveryPlan`）

```rust
let plan = RecoveryPlanner::plan(&inventory)?;
let report = engine.restore_from_inventory(&inventory).await?;
```

| 类型 | 说明 |
| --- | --- |
| `RecoveryEntry` | 待装载插件：id、名称、wasm 路径、可选版本 |
| `RecoverySkip` | 被跳过项及原因（`disabled`、`invalid entry`、`wasm file not found`、`already registered`） |
| `RecoveryPlan` | 条目与跳过项集合，`to_text()` 可打印 |
| `RecoveryReport` | `restored` / `skipped` / `failed` 三组结果，`is_success()` |

恢复只装载**尚未注册**的插件；已注册的记入 skipped，不会重复加载或覆盖线上版本。

### 11.6 回滚（`rollback_to_previous`）

```rust
let config = engine.rollback_to_previous(&plugin).await?;
```

取 `previous` 记录 → 校验配置 → 卸载当前版本 → 装载旧版本 → 返回旧配置。历史不足时返回 `HotEngineError::NotFound`。回滚后两个版本交替出现在栈顶，可再次回滚切回。

### 11.7 错误行为

| 场景 | 错误 |
| --- | --- |
| 预算值非法（0） | `Configuration` |
| fuel 耗尽 | `Runtime`（内核 trap） |
| 时长超限 | `Runtime`（`exceeded call budget`） |
| 历史版本不足 | `NotFound` |
| 清单条目非法或文件缺失 | 不报错，记入 `RecoverySkip` |

---

## 附：模块一览

| 模块 | 主要类型 | 定位 |
| --- | --- | --- |
| `stats` | `EngineStats`、`CallStatsSnapshot` | 调用统计 |
| `audit` | `AuditLog`、`EngineEvent` | 事件审计 |
| `audit_query` | `AuditQuery` | 审计检索 |
| `audit_export` | `AuditExporter` | 审计导出 |
| `breaker` | `PluginBreakers`、`CircuitBreaker` | 熔断 |
| `health` | `HealthEvaluator` | 健康评估 |
| `alert` | `AlertEngine`、`AlertRule` | 告警 |
| `window` | `PluginWindows`、`SlidingWindow` | 滑动窗口 |
| `trace` | `TraceContext`、`TraceLog` | 调用追踪 |
| `diagnostics` | `DiagnosticsReport` | 诊断汇总 |
| `lifecycle` | `LifecycleTracker` | 生命周期 |
| `metrics_export` | `MetricsExporter` | 指标导出 |
| `metrics_compare` | `MetricsComparison` | 指标对比 |
| `guard` | `WasmFileGuard` | 文件预检 |
| `pipeline` | `LoadGate` | 加载门禁 |
| `trust` | `TrustStore` | 信任清单 |
| `redact` | `RedactionPolicy` | 脱敏 |
| `bloom` | `BloomFilter` | 指纹去重 |
| `canary` | `CanaryRegistry` | 灰度 |
| `plugin_locks` | `PluginLocks` | 每插件门闩 |
| `idempotency` | `IdempotencyCache` | 幂等 |
| `limiter` | `PluginRateLimiters` | 限流 |
| `quota` | `QuotaTracker` | 配额 |
| `retry` | `RetryPolicy` | 重试策略 |
| `retry_queue` | `RetryQueue` | 延迟重试 |
| `options` | `EngineOptions` | 配置聚合 |
| `ini` | `IniDocument` | INI 读写 |
| `env_config` | `EnvConfig` | 环境变量 |
| `inventory` | `PluginInventory` | 清单持久化 |
| `version_set` | `VersionRange` | 版本约束 |
| `upgrade` | `UpgradePolicy`、`UpgradeDecision` | 升级决策 |
| `catalog` | `WasmCatalog` | 目录扫描 |
| `call_request` | `CallRequest` | 请求校验 |
| `fsx` | 原子写/限额读 | 文件操作 |
| `fs_watch` | `FileWatcher` | 文件变化 |
| `clock` | RFC3339 | 时间格式 |
| `json_builder` | `JsonObject`、`JsonValue` | JSON 输出 |
| `text_table` | `TextTable` | 表格渲染 |
| `text_util` | 格式化函数 | 文本工具 |
| `budget` | `BudgetStore`、`CallBudget` | 调用预算 |
| `recovery` | `RollbackStack`、`VersionRecord` | 版本历史 |
| `recovery_plan` | `RecoveryPlanner`、`RecoveryPlan` | 恢复计划 |
| `recovery_run` | `RecoveryReport`、`rollback_to_previous` | 恢复执行 |
