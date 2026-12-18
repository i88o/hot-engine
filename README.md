
## Disclaimer / 免责声明

This project involves AI-assisted development and refactoring.
Please read the [Disclaimer](DISCLAIMER.md) before use.

本项目使用 AI 辅助开发及迭代重构。
使用前请务必阅读 [免责声明](DISCLAIMER.md)。

# Hot Engine

Hot Engine 是一个基于 **Rust、Tokio 和 wasmi** 构建的 Wasm 插件动态加载与热更新引擎。

项目以独立 Rust Library 的形式提供能力，负责 Wasm 插件的加载、调用、版本管理和热更新。通过 UniFFI 提供跨语言接口，使 Python、Kotlin 等语言能够使用同一套 Rust 引擎。

## 1. 核心功能

当前已实现的核心能力：

- **动态加载**：通过插件 ID 和 Wasm 文件路径加载插件。
- **插件调用**：根据插件 ID 调用 Wasm 插件导出的方法。
- **多插件管理**：一个 Engine 可以同时管理多个独立插件。
- **Generation 版本管理**：每次加载或更新都会创建新的 Generation。
- **热更新**：新版本加载并通过健康检查后，切换为当前版本。
- **失败回滚**：新版本加载或健康检查失败时，保留原有可用版本。
- **并发安全**：通过 Tokio 管理异步任务，并使用独立 Worker 线程执行同步 Wasm 调用。
- **跨语言调用**：通过 UniFFI 暴露 Rust 引擎接口。

## 2. 项目架构

项目采用分层设计，将公共接口、核心管理逻辑、Wasm Runtime 和跨语言适配分离。

```text
                    Rust Consumer
                         |
                         v
                    hot-engine
                      Facade
                         |
             +-----------+-----------+
             |           |           |
             v           v           v
       hot-engine-api  hot-engine-core  hot-engine-runtime
                         |                    |
                         |                    v
                         |                 wasmi
                         |
                         v
                   Generation / Worker
```

跨语言调用：

```text
Python / Kotlin
       |
       v
UniFFI Generated Bindings
       |
       v
hot-engine-uniffi
       |
       v
hot-engine
       |
       v
Core + Runtime + API
```

### Crate 职责

| Crate | 职责 |
|---|---|
| `hot-engine-api` | 公共类型、配置、错误和插件 ID |
| `hot-engine-core` | Generation 管理、Worker 生命周期、插件管理和注册 |
| `hot-engine-runtime` | wasmi Runtime 适配，实现 Wasm 加载与调用 |
| `hot-engine` | Facade，组装各模块并提供统一 Rust API |
| `hot-engine-uniffi` | UniFFI 跨语言接口，提供 Python、Kotlin 等语言绑定（消费端首选通道）
| `hot-engine-cabi` | C ABI 稳定接口（cdylib + C 头文件），独立兜底通道

核心设计原则：Core 不直接依赖 wasmi，Runtime 负责具体 Wasm 执行实现，Facade 为消费者提供统一入口。

> **运行时说明**：Wasm 执行层已从 Extism（宿主函数 + PDK 路线）迁移到 wasmi（纯 WASI 解释器），插件通过 WASI 导出 `memory` 等标准接口与引擎交换数据；Extism PDK 插件样例保留在 `examples/` 下作对照。

## 3. 热更新机制

Hot Engine 使用 Generation 管理插件版本。

热更新的基本流程：

1. 创建新的 Generation。
2. 加载新的 Wasm 插件。
3. 执行指定的健康检查函数。
4. 健康检查成功后，原子切换当前 Generation。
5. 新请求使用新版本，已经持有旧 Generation 的请求可以继续执行。
6. 旧 Generation 不再被引用后释放资源。

如果新版本加载或健康检查失败，则取消本次更新，原版本继续提供服务。

## 4. Python 调用示例

通过 UniFFI 生成 Python Binding 后，可以直接使用 Rust Hot Engine。

```python
from hot_engine_uniffi import HotEngine

engine = HotEngine()

# 加载插件
engine.load_plugin(
    "coupon",
    "Coupon_1.wasm"
)

# 调用插件方法
result = engine.call(
    "coupon",
    "version",
    b""
)

print(result.decode("utf-8"))

# 热更新插件
engine.reload_plugin(
    "coupon",
    "Coupon_2.wasm",
    "health_check",
    b""
)
```

## 5. 测试矩阵与可靠性

全部测试在本仓库直接可复跑，当前全部通过：

| 层级 | 内容 | 结果 |
|---|---|---|
| Rust 单元/集成 | `cargo test --workspace`（API/Core/Runtime/Facade/C ABI/UniFFI） | 36 套件全绿 |
| Python 绑定 | UniFFI 全链路 + gRPC 客户端 × 参考服务端（`clients/python`） | 45 OK |
| Kotlin 真机驱动 | `KotlinDrive.kt` 9 场景（加载/调用/热更/竞态拒载/回滚/卸载） | ALL-PASS（249ms） |
| Kotlin/Java 单元+门面 | 42 found / 41 successful（1 个按环境跳过）/ 0 failed | 全绿 |
| 跨语言 gRPC IT | Kotlin 客户端 × Python 参考服务端（CheckUpdates/分块下载/SHA-256/ReportStatus/GetManifest） | 2/2 |
| 真引擎集成 IT | `NativeEngineIT`：UniFFI 加载+调用、热更新、坏插件回滚、C ABI 兜底全流程、真引擎端到端 | 5/5 |

### 5.0 治理与安全模块测试覆盖

`hot-engine` 门面新增的治理模块均有独立测试文件，与实现一一对应：

| 模块 | 测试文件 | 覆盖内容 |
|---|---|---|
| 耗时分布 | `tests/latency.rs` | 环形缓冲容量、P50/P90/P95/P99 分位、长尾可见性、插件隔离、重置 |
| 灰度发布 | `tests/rollout.rs` | 流量分桶、失败率统计、自动回滚、观察窗口、阶段流转 |
| 灰度接入热更 | `tests/canary_reload.rs` | 候选版本流量切换、评估、晋升、回滚、收尾 |
| 重启状态恢复 | `tests/state_restore.rs` | 文本序列化往返、预算/灰度/并发限制还原、非法输入拒绝 |
| 函数级能力白名单 | `tests/capability.rs` | 默认拒绝、通配符、注册/注销、文本往返、参数校验 |
| 插件签名验签 | `tests/signature.rs` | SHA-256/HMAC-SHA256 向量、签名确定性、篡改检测、常量时间比较 |
| 依赖拓扑 | `tests/dependency.rs` | 自依赖拒绝、直接/间接环检测、拓扑加载顺序、卸载前置校验 |
| 资源配额 | `tests/resource_quota.rs` | 默认配额、插件级覆盖、内存/实例/输出体积校验 |

### 5.1 并发竞态修复（企业级测试发现）

真机并发测试暴露了插件热更新过程中的双通道竞态：`reload` 进行到 Worker 切换阶段时，并发的 `call` 可能同时操作旧、新两代 Worker，导致状态机错乱（表现为重复卸载/空指针）。修复要点：

- Generation 切换与 Worker 替换统一收敛到 per-plugin 的互斥临界区，`reload` 与 `call` 在同一插件上严格串行；
- 热更新完成后旧 Generation 延迟释放，保证正在执行的旧请求安全退出；
- 回归验证：`KotlinDrive.kt` 的 `broken-reload` 场景在 16ms 内连续三次拒绝坏插件并保留旧版本继续服务（`still-serving`），真机驱动全场景通过。

复跑方式见 [clients/README.md](clients/README.md) 第 6 节（`build-clients.sh` / `run-client-tests.sh`，`WITH_NATIVE=1` 启用真引擎集成）。


## 6. 技术栈

- Rust：核心实现语言
- Tokio：异步运行时
- wasmi 0.44：Wasm 解释执行环境（纯 Rust，无外部依赖）
- UniFFI：跨语言接口生成（Python / Kotlin 绑定）
- JNA + C ABI：Java 门面与三端共用兜底通道
- gRPC / Protobuf：生产更新分发协议（另留 JSON 临时调试通道）

## 7. 项目定位与后续方向

Hot Engine 主要作为可复用的 Wasm 插件运行与生命周期管理基础库，为上层业务提供统一的插件加载、调用和热更新能力。

当前优先保证核心生命周期管理、插件隔离、热更新和跨语言调用的稳定性。

已完成：Kotlin / Java / Python 三端消费端（UniFFI 首选 + C ABI 兜底）、gRPC 分发、JSON 调试通道、企业级测试矩阵。

### 7.1 治理与安全能力

`hot-engine` 门面在核心生命周期之上提供一组可独立启用的治理模块，全部为纯 Rust 实现，不引入新依赖：

| 能力 | 入口 | 说明 |
|---|---|---|
| 耗时分布 | `LatencyTracker` | 每插件固定容量环形缓冲，输出 P50/P90/P95/P99 与长尾比 |
| 灰度发布 | `RolloutRegistry` | 按插件 ID 稳定哈希分桶，支持观察窗口、失败率阈值与自动回滚 |
| 灰度接入热更 | `CanaryReloader` | 包装 `PluginManager`，热更后按比例放量，评估通过再晋升 |
| 重启状态恢复 | `EngineState` / `PluginState` | 文本格式持久化插件路径、预算、并发限制与灰度阶段，重启后还原 |
| 函数级能力白名单 | `CapabilityRegistry` | 默认拒绝，按插件声明可调用函数，支持通配符 |
| 插件签名验签 | `SignatureStore` | 纯 Rust SHA-256 + HMAC-SHA256，常量时间比较，支持文件级签名 |
| 依赖拓扑 | `DependencyGraph` | 自依赖与环检测、拓扑加载顺序、卸载前置校验 |
| 资源配额 | `ResourceQuotaRegistry` | 插件级内存、实例数、输出体积上限，支持默认值与覆盖 |

后续计划：

- 完善 gRPC 服务端的多租户与鉴权能力。
- 将签名验签接入插件加载主链路，形成发布方签名 + 客户端验签的强制路径。
- 沉淀更多业务侧体检（BusinessDescription）样例。

暂不引入复杂的任务编排、批处理、动态资源池或独立服务端架构，保持核心引擎轻量、独立和可复用。
## 8. 消费端（Clients）：Kotlin / Java / Python

三端统一的 WASM 插件热更新消费端（详见 [clients/README.md](clients/README.md)）：

- **引擎通道**：UniFFI 绑定（首选）+ C ABI（`crates/hot-engine-cabi`，独立兜底），`EnginePortProvider` 自动降级；
- **更新策略**：注册过的插件按策略自动热更；未声明插件一律拒绝（NOT_DECLARED）并提示手动声明；一次性导入插件的修复补丁（PATCH）自动热更，MINOR/MAJOR 必须手动声明；
- **单文件清单**：`manifest.json` 管理全部插件（版本/策略/SHA-256/审计历史），原子写入 + `.bak` 备份 + 损坏自动恢复；
- **更新分发**：生产 Protobuf + gRPC（`protos/hot_update.proto`，含流式下载与状态上报），临时调试用普通 JSON（`JsonFileUpdateFeed`）；
- **声明文件**：C 头文件（`include/hot_engine.h`）、Python `.pyi`（含 PEP 561 `py.typed`）、UniFFI 生成绑定；
- **业务识别**：安装前临时体检插件读取 `BusinessDescription`（如 `Coupon`）与期望业务比对。

测试矩阵：Kotlin/Java/Python 单元 + 流程（fake 端口）+ 真引擎真 wasm 集成 + 跨语言 gRPC（Python 参考服务端 × Kotlin/Java/Python 客户端）。

