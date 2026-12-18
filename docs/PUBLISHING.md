# crates.io 文档与发布指南

本文说明 hot-engine 的 Rust 文档（rustdoc / docs.rs）现状、生成方式，以及在 crates.io 发布前需要确认的元数据与步骤。

## 1. 文档分层

| 层次 | 位置 | 内容 |
| --- | --- | --- |
| 功能文档 | `docs/FEATURES.md` | 全部功能模块的用途、API 表格、用法流程、持久化格式 |
| crate 文档 | `crates/hot-engine/src/lib.rs` 顶部 `//!` | 概览、功能分组表、快速开始、受控热更新、可观测性、错误处理 |
| 模块文档 | 每个 `src/*.rs` 顶部 `//!` | 单模块职责与关键能力说明 |
| API 文档 | 由 rustdoc 从源码生成 | 所有 `pub` 类型、方法、字段的签名与说明 |

crate 文档中的示例使用 `no_run` 标记，`cargo test` 会编译但不执行，避免依赖真实 wasm 文件。

## 2. 本地生成文档

```bash
cargo doc --no-deps -p hot-engine --open
```

只生成 facade crate 的文档（推荐，速度快）：

```bash
cargo doc --no-deps -p hot-engine -p hot-engine-api
```

生成结果位于 `target/doc/hot-engine/index.html`。

检查文档链接与代码块是否有效：

```bash
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p hot-engine
```

## 3. docs.rs 行为说明

- docs.rs 默认执行 `cargo doc --all-features`，本 crate 无 feature 开关，按默认构建。
- 构建工具链版本由 `Cargo.toml` 的 `rust-version` 或 docs.rs 默认稳定版决定；本项目 `edition = "2024"`，需要 Rust 1.85 及以上。
- docs.rs 会自动在页面顶部渲染 crate 文档的 `//!` 内容与模块索引。
- 若需要固定构建配置，可在 `Cargo.toml` 增加：

```toml
[package.metadata.docs.rs]
all-features = false
rustdoc-args = ["--cfg", "docsrs"]
```

## 4. 已配置的 crates.io 元数据

`crates/hot-engine/Cargo.toml`：

```toml
name = "hot-engine"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "WebAssembly plugin engine with hot reload, health tracking, circuit breaking, auditing and configuration governance"
documentation = "https://docs.rs/hot-engine"
keywords = ["wasm", "webassembly", "plugin", "hot-reload", "wasmi"]
categories = ["wasm", "development-tools"]
```

`crates/hot-engine-api/Cargo.toml`：

```toml
name = "hot-engine-api"
description = "Shared plugin identifiers, configuration and error types for the hot-engine WebAssembly plugin engine"
documentation = "https://docs.rs/hot-engine-api"
keywords = ["wasm", "webassembly", "plugin", "error"]
categories = ["wasm"]
```

工作区版本与许可证统一在根 `Cargo.toml` 的 `[workspace.package]` 维护：

```toml
version = "0.1.0"
edition = "2024"
license = "MIT"
```

## 5. 发布前检查清单

1. 编译与测试

```bash
cargo check --workspace --all-targets
cargo test --workspace
```

2. 文档构建无警告

```bash
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p hot-engine
```

3. 打包内容核对（确认未包含 target、测试数据等）

```bash
cargo package -p hot-engine-api --list
cargo package -p hot-engine --list
```

4. 干跑发布（不真正上传）

```bash
cargo publish -p hot-engine-api --dry-run
cargo publish -p hot-engine --dry-run
```

5. 正式发布顺序（被依赖方先发布）

```text
hot-engine-api → hot-engine-core → hot-engine-runtime → hot-engine
```

`hot-engine` 依赖前三个 crate，必须在它们出现在 crates.io 之后再发布，否则校验会失败。

## 6. 版本与文档同步约定

- 每次功能新增或行为变更，同步更新 `docs/FEATURES.md` 对应章节与模块顶部 `//!`。
- 对外可见 API 变化需要提升 `[workspace.package] version`。
- 发布后 docs.rs 构建通常需要数分钟，可在 `https://docs.rs/crate/hot-engine` 查看构建日志。

## 7. 当前文档覆盖情况

- crate 级文档：`hot-engine` 已包含概览、模块分组、快速开始、受控热更新、可观测性、错误处理示例。
- 模块级文档：39 个 `src/*.rs` 模块均已有 `//!` 说明。
- 功能文档：`docs/FEATURES.md` 覆盖运行时、观测、稳定性、安全、配置、文件与工具六大类共 28 个功能域。
- `hot-engine-api`、`hot-engine-core`、`hot-engine-runtime`、`hot-engine-uniffi`、`hot-engine-cabi` 目前只有 crate 内既有注释，如需完整 docs.rs 展示，可按同一模式补充 crate 级 `//!`。
