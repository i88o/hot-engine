"""Hot Engine 消费端 Python 绑定。

架构说明（对应需求）：

1. **引擎通道：UniFFI 优先，C ABI 兜底**
   - :class:`UniffiHotEnginePort` 包装 UniFFI 生成的自包含绑定
     （``hot_engine_uniffi.py``，纯 ctypes 实现，无 PyO3 依赖）。
   - :class:`CabiHotEnginePort` 通过 ctypes dlopen 动态库
     ``libhot_engine_cabi.so``，调用稳定 C ABI。
   - :func:`EnginePortProvider.create_preferred` 自动选择：
     优先 UniFFI，失败自动降级 C ABI。

2. **清单与策略**：一个 JSON 清单文件管理全部 wasm 插件
   （版本、来源、策略、历史），策略区分
   ``AUTO_HOT_UPDATE``（注册过的插件自动热更）与
   ``ONE_TIME_IMPORT``（一次性导入；修复补丁仍自动热更）、
   ``MANUAL``（一切更新手动声明）。

3. **未声明拒绝**：未注册插件出现在更新流中会被跳过并报告
   ``NOT_DECLARED``，不会自动加载。

典型用法::

    from hot_engine_client import (
        HotUpdateClient, EnginePortProvider, UpdatePolicy,
        JsonFileUpdateFeed, AvailableUpdate,
    )

    port, channel = EnginePortProvider.create_preferred("target/release")
    client = HotUpdateClient(
        manifest_path="data/hot-plugins.json",
        store_root="data/store",
        engine=port,
    )
    client.boot()

    # 注册：自动热更新
    client.declare(DeclarationRequest(
        plugin_id="coupon",
        policy=UpdatePolicy.AUTO_HOT_UPDATE,
        wasm_source="wasm/coupon-1.0.0.wasm",
        business="Coupon",
    ))

    # 一次性导入：仅补丁自动热更
    client.declare(DeclarationRequest(
        plugin_id="legacy-report",
        policy=UpdatePolicy.ONE_TIME_IMPORT,
        wasm_source="wasm/report-2.1.0.wasm",
        business="Report",
        patch_hot_update=True,
    ))

    report = client.sync(JsonFileUpdateFeed("debug/updates.json"))
    client.close()
"""

from .errors import ErrorCode, HotUpdateClientException
from .version import ChangeKind, SemVer, change_kind_from
from .policy import PolicyDecision, UpdatePolicy, allows_auto_apply
from .json_utils import StrictJson
from .store import Checksum, PluginStore
from .manifest import (
    ManifestDefaults,
    HistoryEvent,
    PluginEntry,
    PluginManifest,
)
from .engine_port import (
    CabiHotEnginePort,
    EnginePortProvider,
    HotEnginePort,
    UniffiHotEnginePort,
)
from .client_types import (
    AvailableUpdate,
    BootReport,
    ClientOptions,
    DeclarationRequest,
    IntegrityIssue,
    InspectionReport,
    SyncReport,
    UpdateOutcome,
    UpdateRequest,
    UpdateResultStatus,
)
from .feeds import JsonFileUpdateFeed, UpdateFeed
from .client import HotUpdateClient

__version__ = "0.1.0"

__all__ = [
    # 引擎通道
    "EnginePortProvider",
    "HotEnginePort",
    "UniffiHotEnginePort",
    "CabiHotEnginePort",
    # 客户端
    "HotUpdateClient",
    "ClientOptions",
    # 请求与报告
    "DeclarationRequest",
    "UpdateRequest",
    "AvailableUpdate",
    "UpdateFeed",
    "JsonFileUpdateFeed",
    "UpdateOutcome",
    "SyncReport",
    "BootReport",
    "InspectionReport",
    "IntegrityIssue",
    "UpdateResultStatus",
    # 策略
    "UpdatePolicy",
    "PolicyDecision",
    "allows_auto_apply",
    # 版本
    "SemVer",
    "ChangeKind",
    "change_kind_from",
    # 清单
    "PluginManifest",
    "PluginEntry",
    "HistoryEvent",
    "ManifestDefaults",
    # 存储
    "PluginStore",
    "Checksum",
    # JSON
    "StrictJson",
    # 错误
    "ErrorCode",
    "HotUpdateClientException",
]
