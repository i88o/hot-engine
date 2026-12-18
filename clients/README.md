# Hot Engine 消费端（Clients）

三端统一的 WASM 插件热更新消费端：**Kotlin / Java / Python**。

- **引擎通道**：优先 **UniFFI** 绑定（`crates/hot-engine-uniffi` 生成），**C ABI（`crates/hot-engine-cabi`）作为独立兜底通道**，`EnginePortProvider` 自动按"UniFFI 优先、C ABI 兜底"选择。
- **更新分发**：生产走 **Protobuf + gRPC**（`protos/hot_update.proto`），临时调试走 **普通 JSON 文件**（`JsonFileUpdateFeed`）。
- **核心语义**：
  - 注册过（已声明）的插件 → 按策略自动热更新；
  - 未声明插件出现在更新流 → 拒绝（`NOT_DECLARED`），提示手动声明；
  - 一次性导入（`ONE_TIME_IMPORT`）插件收到**修复补丁**（PATCH）且 `patchHotUpdate=true` → 仍自动热更；非补丁更新 → 必须手动声明（`declareUpdate`）；
  - `MANUAL` 策略 → 一切更新手动声明。
- **单文件清单**：一个 `manifest.json` 管理全部插件（版本、策略、SHA-256、审计历史），原子写入 + `.bak` 备份 + 损坏自动恢复。

---

## 1. 目录结构

```
clients/
├── src/main/kotlin/com/hotengine/client/   # Kotlin 核心（零平台依赖，可直接用于 Android/JVM）
│   ├── json/        Json.kt        严格 JSON 解析/写出（防重复键/深嵌套/BOM）
│   ├── version/     SemVer.kt      SemVer 2.0.0 + ChangeKind(PATCH/MINOR/MAJOR)
│   ├── policy/      UpdatePolicy.kt 三策略 + 自动应用判定
│   ├── errors/      ClientErrors.kt 统一错误码 + 异常体系
│   ├── store/       PluginStore.kt 工件仓库（SHA-256 / 原子安装 / 路径防护）
│   ├── manifest/    PluginManifest.kt 单文件清单（schema v1）
│   ├── engine/      HotEnginePort.kt     引擎端口接口
│   │                UniffiHotEnginePort.kt  UniFFI 通道（首选）
│   │                CabiHotEnginePort.kt    C ABI 通道（JNA，兜底）
│   │                EnginePortProvider      UniFFI 优先 + C ABI 兜底
│   ├── core/        ClientTypes.kt       请求/结果类型
│   │                HotUpdateClient.kt   编排器（boot/declare/sync/applyPatch/...）
│   └── transport/   GrpcUpdateFeed.kt    gRPC 更新订阅源
│                    JsonFileUpdateFeed.kt JSON 调试订阅源
├── src/main/java/com/hotengine/client/java/ # Java 门面（HotUpdateClientJava + POJO + 双 Feed）
├── src/test/kotlin/...                      # Kotlin 单测 + 集成测试（fake 端口 + 真引擎）
├── src/test/java/...                        # Java 门面测试
├── python/hot_engine_client/                # Python 消费端（UniFFI 优先 + ctypes C ABI 兜底）
│   ├── client.py    HotUpdateClient
│   ├── engine_port.py  HotEnginePort/UniffiHotEnginePort/CabiHotEnginePort/EnginePortProvider
│   ├── transport/…  feeds.py / feeds_grpc.py / grpc_server.py（参考服务端）
│   └── hot_engine_client.pyi           类型声明文件（PEP 561，含 py.typed）
├── python/tests/                            # Python 单测 + 集成测试
├── generated/                               # protoc / uniffi-bindgen 生成产物
│   ├── java/     gRPC Java 桩
│   ├── python/   gRPC Python 桩（含 .pyi）
│   ├── kotlin-uniffi/   UniFFI Kotlin 绑定
│   └── python-uniffi/   UniFFI Python 绑定
└── third-party/jars/                        # gRPC 运行时依赖（Maven Central 拉取）
```

## 2. 核心概念

### 2.1 更新策略

| 策略 | 含义 | PATCH 补丁 | MINOR/MAJOR |
|---|---|---|---|
| `AUTO_HOT_UPDATE` | 注册过的插件，全自动热更 | 自动 | 自动 |
| `ONE_TIME_IMPORT` | 一次性导入 | `patchHotUpdate=true` 时自动热更，否则手动 | **必须手动声明** |
| `MANUAL` | 全手动 | 手动 | 手动 |

判定入口：`allowsAutoApply(policy, changeKind, patchHotUpdate)`（三端实现一致，测试矩阵对齐）。

### 2.2 未声明插件的处理（核心需求）

`sync(feed)` 遇到清单中不存在的插件 ID 时**不会安装**，返回
`NOT_DECLARED` 结果并提示 *"plugin not declared; manual declaration required (call declare() first)"*。
未声明插件的唯一准入入口是 `declare()`（含 SHA-256 校验 → 临时体检 → 业务比对 → 原子安装 → 引擎加载 → 清单落盘）。

### 2.3 一次性导入的修复补丁（核心需求）

`ONE_TIME_IMPORT` + `patchHotUpdate=true` 时，`sync()` / `applyPatch()` 收到
`PATCH`（SemVer 修订号变更，或 feed 显式 `isPatch=true`）→ 自动热更；
MINOR/MAJOR → 抛出 `NOT_A_PATCH`/跳过并提示改用 `declareUpdate()`。

### 2.4 清单（manifest.json）

```json
{
  "schemaVersion": 1,
  "defaults": {"healthCheckFunction": "health_check", "versionFunction": "version", "businessDescriptionFunction": "BusinessDescription"},
  "plugins": {
    "coupon": {
      "pluginId": "coupon", "business": "Coupon", "policy": "ONE_TIME_IMPORT",
      "patchHotUpdate": true, "currentVersion": "1.0.1",
      "installedAt": 1700000000000, "sourceUri": "...", "sha256": "...",
      "history": [{"action": "install", "version": "1.0.0", "at": 1700000000000, "detail": null}]
    }
  }
}
```

写入链：`tmp + fsync` → 旧文件轮换 `.bak` → `os.replace/ATOMIC_MOVE` 原子替换；
启动时损坏恢复：主文件 → `.bak` → 隔离损坏文件（`quarantine/`）并抛恢复失败。

### 2.5 体检（inspect）

安装前用临时插件（`__inspect__<uuid>`）加载 wasm 并调用三个探针函数（默认
`health_check` / `version` / `BusinessDescription`），完成健康检查、版本自述读取与
**业务识别**（与请求的 business 比对，如 `Coupon`），随后卸载临时插件。

## 3. 快速开始

### 3.1 Kotlin

```kotlin
import com.hotengine.client.core.*
import com.hotengine.client.manifest.PluginManifest
import com.hotengine.client.policy.UpdatePolicy
import com.hotengine.client.store.PluginStore
import com.hotengine.client.engine.EnginePortProvider
import com.hotengine.client.transport.JsonFileUpdateFeed
import java.nio.file.Path

fun main() {
    val root = Path.of("/var/lib/myapp/hot-plugins")
    val manifest = PluginManifest()
    val store = PluginStore(root)
    val (engine, channel) = EnginePortProvider.createPreferred(null) // UniFFI 优先，C ABI 兜底

    val client = HotUpdateClient(manifest, store, engine)
    val boot = client.boot()                       // 启动对账：清单恢复 + 插件重载
    println("restored=${boot.pluginsRestored}")

    // 未注册插件 → 手动声明（唯一准入）
    client.declare(
        DeclarationRequest.Builder("coupon", UpdatePolicy.ONE_TIME_IMPORT)
            .wasmSource(Path.of("/tmp/coupon-1.0.0.wasm"))
            .business("Coupon")                    // 业务识别比对
            .build()
    )

    // 更新订阅（gRPC 生产 / JSON 调试）
    val report = client.sync(JsonFileUpdateFeed(Path.of("/tmp/feed.json")))
    // ONE_TIME_IMPORT 补丁 → 自动热更；MINOR/MAJOR → skipped(NOT_DECLARED 提示手动声明)

    val out = client.callPlugin("coupon", "BusinessDescription") // → "Coupon"
    client.close(); channel.close()
}
```

### 3.2 Java（适配层）

```java
import com.hotengine.client.java.*;

HotUpdateClientJava client = HotUpdateClientJava.builder()
        .manifestPath(Path.of("/var/lib/myapp/hot-plugins/manifest.json"))
        .storeRoot(Path.of("/var/lib/myapp/hot-plugins"))
        .preferredPort(true)                       // UniFFI 优先，C ABI 兜底
        .build();

BootReportInfo boot = client.boot();
client.declare(JavaDeclarationRequest.builder()
        .pluginId("coupon").policy(UpdatePolicy.AUTO_HOT_UPDATE)
        .wasmSource(Path.of("/tmp/coupon-1.0.0.wasm"))
        .business("Coupon").build());

SyncReportInfo report = client.sync(new GrpcUpdateFeed("127.0.0.1:50051", "java-app", null));
client.close();
```

### 3.3 Python

```python
from pathlib import Path
from hot_engine_client import (
    HotUpdateClient, DeclarationRequest, UpdatePolicy, EnginePortProvider,
    GrpcUpdateFeed, JsonFileUpdateFeed,
)

engine, channel = EnginePortProvider.create_preferred()   # UniFFI 优先，C ABI 兜底
client = HotUpdateClient(
    manifest_path=Path("data/manifest.json"),
    store_root=Path("data"),
    engine=engine,
)
client.boot()

client.declare(DeclarationRequest(
    plugin_id="coupon", policy=UpdatePolicy.ONE_TIME_IMPORT,
    wasm_source=Path("coupon-1.0.0.wasm"), business="Coupon",
))

report = client.sync(GrpcUpdateFeed(target="127.0.0.1:50051", client_id="py-app",
                                    download_dir=Path("downloads")))
# report.outcomes → APPLIED / SKIPPED / FAILED / NOT_DECLARED

client.close()
channel.close()
```

## 4. 引擎通道

| 通道 | 绑定 | 适用 | 说明 |
|---|---|---|---|
| UniFFI（首选） | `crates/hot-engine-uniffi` 生成的 Kotlin / Python 绑定 | 三端主链路 | 类型安全、异常映射完整（`FfiError` 6 变体） |
| C ABI（兜底） | `libhot_engine_cabi.so` + `include/hot_engine.h` | UniFFI 不可用时 / FFI 环境受限 | 稳定 C 接口：错误码 + `last_error` + `catch_unwind` 防 panic 穿越 |

`EnginePortProvider`（三端同名）：
- `createPreferred()` → 尝试 UniFFI，失败自动落到 C ABI；
- `CABI_ONLY` / `UNIFFI_FIRST` 偏好可显式指定；
- Kotlin/Java 经 JNA、Python 经 ctypes 调用同一 `libhot_engine_cabi.so`。

## 5. 更新分发

- **生产：Protobuf + gRPC** — `protos/hot_update.proto`（`HotUpdateService`：
  GetManifest / CheckUpdates / DownloadPlugin(流式分块) / ReportStatus）。
  参考服务端：`python/hot_engine_client/grpc_server.py`（JSON 仓库驱动，测试/演示用）。
- **临时调试：普通 JSON** — `JsonFileUpdateFeed`（三端），格式见其文件头注释。

## 6. 构建与测试

```bash
# Rust（引擎 + cabi + 单测）
cargo build --workspace --release
cargo test  --workspace --release

# 生成绑定与桩
./protos/generate-stubs.sh              # gRPC Java/Python（含 .pyi）
cargo run -p hot-engine-uniffi --features cli --bin uniffi-bindgen -- \
    generate --library target/release/libhot_engine_uniffi.so \
    --language kotlin --out-dir clients/generated/kotlin-uniffi
cargo run -p hot-engine-uniffi --features cli --bin uniffi-bindgen -- \
    generate --library target/release/libhot_engine_uniffi.so \
    --language python --out-dir clients/generated/python-uniffi

# Java gRPC 运行时 jar（Maven Central）
./scripts/fetch-grpc-jars.sh

# 编译三端客户端
JAVA_HOME=/opt/tools/jdk-11.0.33.1+1 ./scripts/build-clients.sh /root/kt-build
```

测试矩阵：
- **Kotlin**：`UnitPrimitivesTest`（JSON/SemVer/策略/清单/仓库）+ `ClientFlowsTest`（声明/同步/补丁/恢复）+ `NativeEngineIT`（真引擎 × 真 wasm）+ `GrpcTransportIT`（跨语言 gRPC）；
- **Java**：`JavaFacadeTest`（门面全链路，fake 端口）；
- **Python**：`test_units` / `test_client_flows` / `test_grpc` / `test_integration_native`。

## 7. 错误码

统一 `ErrorCode`（三端一致），关键字段：

| 错误码 | 场景 |
|---|---|
| `ALREADY_DECLARED` | 重复声明（改用 declareUpdate/applyPatch） |
| `NOT_DECLARED` | 未声明插件拒绝自动更新（核心需求） |
| `NOT_A_PATCH` | applyPatch 收到非补丁版本 |
| `VERSION_CONFLICT` | 目标版本不高于当前 / 自动降级 |
| `BUSINESS_MISMATCH` | BusinessDescription 与期望业务不一致 |
| `CHECKSUM_MISMATCH` | SHA-256 校验失败 |
| `MANIFEST_PARSE` / `MANIFEST_RECOVERY_FAILED` | 清单损坏 / 恢复失败 |
| `ENGINE_ERROR` | 引擎操作失败（含 C ABI 错误码映射） |
