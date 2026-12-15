

glm-5.3
sensenova-6.8-flash-lite
sensenova-6.8-flash
deepseek-flash


https://token.sensenova.cn/v1
sk-ft-v2-01a25e14-84f2-7242-ba99-4a170b05ab14.aYwJzlvpV3Cg81Rx8DtvJQMXs-XhxMBREXSYriRZ7zg.Ad_n7rB85PdB7nWIVQrk1dI



deepseek/deepseek-v4.1-flash-1017
deepseek/deepseek-v4.1-flash-1017:free

https://api.fortytwo.network/v1
sk-KlkFAAm2C8lDBy4EUN9sSRLiQyityWVW


deepseek-v4-flash-202605
deepseek/deepseek-v4-flash-vision-exp
hy4-preview

https://tokenhub.tencentmaas.com/v1

sk-x3lWTn7J72UaltZ5Y7XkkZssQfmkwpd6b8kXBerunqgujO3P
先阅读.clinerules文件然后继续任务



# Hot Engine

Hot Engine 是一个基于 **Rust、Tokio 和 Extism** 构建的 Wasm 插件动态加载与热更新引擎。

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
                         |                Extism SDK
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
| `hot-engine-runtime` | Extism Runtime 适配，实现 Wasm 加载与调用 |
| `hot-engine` | Facade，组装各模块并提供统一 Rust API |
| `hot-engine-uniffi` | UniFFI 跨语言接口，提供 Python、Kotlin 等语言绑定 |

核心设计原则：Core 不直接依赖 Extism，Runtime 负责具体 Wasm 执行实现，Facade 为消费者提供统一入口。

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

## 5. 当前测试情况

目前已经完成以下验证：

- Workspace Rust 项目编译与测试。
- 多插件独立管理测试。
- Generation 生命周期与版本切换测试。
- Worker 生命周期测试。
- Extism Wasm 插件加载和调用测试。
- Python UniFFI Binding 生成与调用测试。
- Python 加载 v1、热更新至 v2 的测试。
- 新版本健康检查失败后，旧版本继续正常工作的回滚测试。

Python 测试已验证以下流程：

```text
加载 v1
  |
  v
调用 version -> v1
  |
  v
热更新到 v2
  |
  v
调用 version -> v2
  |
  v
尝试更新到 broken.wasm
  |
  v
健康检查失败
  |
  v
旧版本 v2 继续正常运行
```

**当前阶段：Python 调用链路已完成基本验证，Kotlin Binding 尚未完成验证。**

## 6. 技术栈

- Rust：核心实现语言
- Tokio：异步运行时
- Extism：Wasm 插件运行环境
- UniFFI：跨语言接口生成
- Python：当前已验证的跨语言消费端
- Kotlin：计划支持的跨语言消费端

## 7. 项目定位与后续方向

Hot Engine 主要作为可复用的 Wasm 插件运行与生命周期管理基础库，为上层业务提供统一的插件加载、调用和热更新能力。

当前优先保证核心生命周期管理、插件隔离、热更新和跨语言调用的稳定性。

后续计划：

- 完成 Kotlin Binding 生成与调用验证。
- 完善 Python、Kotlin 消费端使用示例。
- 进一步完善公共 API 和错误处理。
- 补充跨语言热更新与回滚测试。

暂不引入复杂的任务编排、批处理、动态资源池或独立服务端架构，保持核心引擎轻量、独立和可复用。