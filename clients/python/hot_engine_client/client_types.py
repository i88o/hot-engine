"""消费端公共类型：请求、报告、订阅源条目（Python 消费端）。

与 Kotlin / Java 端字段一一对应，保证跨端一致。
"""

from __future__ import annotations

import threading
import uuid
from abc import ABC, abstractmethod
from dataclasses import dataclass, field
from enum import Enum
from pathlib import Path
from typing import Callable, List, Optional

from .errors import ErrorCode, HotUpdateClientException
from .policy import UpdatePolicy
from .version import ChangeKind, SemVer, change_kind_from
from .version import ChangeKind, SemVer


class UpdateResultStatus(Enum):
    """单条更新处理结果。"""

    APPLIED = "APPLIED"            # 已自动热更
    SKIPPED = "SKIPPED"            # 按策略跳过（reason 说明原因）
    FAILED = "FAILED"              # 尝试应用但失败（引擎/校验错误）
    NOT_DECLARED = "NOT_DECLARED"  # 未声明插件被拒绝


@dataclass
class ClientOptions:
    """客户端可选配置。

    :param probe_timeout_ms: 预留：体检探针超时（当前探针为同步调用）。
    :param max_history_events: 清单中每个插件保留的最大历史事件数。
    :param sync_fail_fast: sync 中单条失败是否中断整轮（默认 False，逐条收集结果）。
    """

    probe_timeout_ms: Optional[int] = None
    max_history_events: int = 100
    sync_fail_fast: bool = False


@dataclass
class DeclarationRequest:
    """首次声明插件请求（未注册插件的唯一准入入口）。

    :param plugin_id: 插件 ID（白名单正则校验）。
    :param policy: 更新策略。
    :param wasm_source: Wasm 文件路径（与 wasm_bytes 二选一）。
    :param wasm_bytes: Wasm 字节内容。
    :param version: 目标版本；None 时询问插件 version 函数。
    :param business: 期望业务标识；严格模式下与插件 BusinessDescription 比对。
    :param patch_hot_update: ONE_TIME_IMPORT 下是否允许自动热更补丁（默认 True）。
    :param source_uri: 来源 URI（审计字段）。
    :param expected_sha256: 期望 SHA-256（提供则强校验）。
    :param replace_existing: 是否允许替换已存在插件（默认 False）。
    """

    plugin_id: str
    policy: UpdatePolicy
    wasm_source: Optional[str] = None
    wasm_bytes: Optional[bytes] = None
    version: Optional[str] = None
    business: Optional[str] = None
    patch_hot_update: bool = True
    source_uri: Optional[str] = None
    expected_sha256: Optional[str] = None
    replace_existing: bool = False

    def validate(self) -> None:
        """参数级校验（引擎/业务校验在 declare 流程中）。"""
        if not self.plugin_id:
            raise HotUpdateClientException(ErrorCode.PLUGIN_ID_INVALID, "plugin_id must not be empty")
        if self.wasm_source is None and self.wasm_bytes is None:
            raise HotUpdateClientException(
                ErrorCode.WASM_FILE_MISSING, "either wasm_source or wasm_bytes is required"
            )
        if self.wasm_source is not None and self.wasm_bytes is not None:
            raise HotUpdateClientException(
                ErrorCode.PLUGIN_ID_INVALID, "wasm_source and wasm_bytes are mutually exclusive"
            )
        if self.version is not None and not SemVer.is_valid(self.version):
            raise HotUpdateClientException(
                ErrorCode.PLUGIN_VERSION_INVALID, f"invalid version: {self.version!r}"
            )


@dataclass
class UpdateRequest:
    """手动声明更新请求（ONE_TIME_IMPORT 非补丁 / MANUAL 一切更新的入口）。"""

    plugin_id: str
    wasm_source: Optional[str] = None
    wasm_bytes: Optional[bytes] = None
    to_version: Optional[str] = None
    business: Optional[str] = None
    source_uri: Optional[str] = None
    expected_sha256: Optional[str] = None

    def validate(self) -> None:
        if not self.plugin_id:
            raise HotUpdateClientException(ErrorCode.PLUGIN_ID_INVALID, "plugin_id must not be empty")
        if self.wasm_source is None and self.wasm_bytes is None:
            raise HotUpdateClientException(ErrorCode.WASM_FILE_MISSING, "wasm payload required")
        if self.to_version is not None and not SemVer.is_valid(self.to_version):
            raise HotUpdateClientException(
                ErrorCode.PLUGIN_VERSION_INVALID, f"invalid to_version: {self.to_version!r}"
            )


@dataclass
class AvailableUpdate:
    """订阅源中的一条可用更新。

    :param plugin_id: 插件 ID。
    :param version: 目标版本。
    :param wasm_source: Wasm 文件路径（与 wasm_bytes 二选一）。
    :param wasm_bytes: Wasm 字节内容。
    :param source_uri: 来源 URI。
    :param sha256: 期望 SHA-256。
    :param is_patch: 是否修复补丁；None 表示按 SemVer 推断。
    """

    plugin_id: str
    version: str
    wasm_source: Optional[str] = None
    wasm_bytes: Optional[bytes] = None
    source_uri: Optional[str] = None
    sha256: Optional[str] = None
    is_patch: Optional[bool] = None

    def resolved_patch_kind(self, current_version: Optional[str]) -> ChangeKind:
        """推断变更类型：显式 is_patch 优先，否则按 SemVer。"""
        if self.is_patch is True:
            return ChangeKind.PATCH
        if self.is_patch is False:
            # 显式非补丁：按主/次/修订推断（通常为 MINOR 或 MAJOR）
            if current_version and SemVer.is_valid(current_version) and SemVer.is_valid(self.version):
                return change_kind_from(current_version, self.version)
            return ChangeKind.MINOR
        if current_version and SemVer.is_valid(current_version) and SemVer.is_valid(self.version):
            return change_kind_from(current_version, self.version)
        return ChangeKind.MINOR


@dataclass
class UpdateOutcome:
    """单条更新的处理结果。"""

    plugin_id: str
    version: str
    status: UpdateResultStatus
    reason: str

    def to_dict(self) -> dict:
        return {
            "pluginId": self.plugin_id,
            "version": self.version,
            "status": self.status.value,
            "reason": self.reason,
        }


@dataclass
class SyncReport:
    """一次 sync(feed) 的整体报告。"""

    total: int = 0
    applied: int = 0
    skipped: int = 0
    failed: int = 0
    not_declared: int = 0
    outcomes: List[UpdateOutcome] = field(default_factory=list)

    def to_dict(self) -> dict:
        return {
            "total": self.total,
            "applied": self.applied,
            "skipped": self.skipped,
            "failed": self.failed,
            "notDeclared": self.not_declared,
            "outcomes": [o.to_dict() for o in self.outcomes],
        }


@dataclass
class BootReport:
    """启动报告：清单恢复与插件 reconcile 结果。"""

    manifest_loaded: bool = False
    recovered_from_backup: bool = False
    quarantined: bool = False
    plugins_restored: List[str] = field(default_factory=list)
    restore_failures: List[dict] = field(default_factory=list)

    def to_dict(self) -> dict:
        return {
            "manifestLoaded": self.manifest_loaded,
            "recoveredFromBackup": self.recovered_from_backup,
            "quarantined": self.quarantined,
            "pluginsRestored": list(self.plugins_restored),
            "restoreFailures": list(self.restore_failures),
        }


@dataclass
class InspectionReport:
    """对任意 Wasm 的体检结果（业务识别）。"""

    business: Optional[str] = None
    version: Optional[str] = None
    health_ok: bool = False
    raw_version_output: Optional[str] = None
    detail: str = ""

    def to_dict(self) -> dict:
        return {
            "business": self.business,
            "version": self.version,
            "healthOk": self.health_ok,
            "rawVersionOutput": self.raw_version_output,
            "detail": self.detail,
        }


@dataclass
class IntegrityIssue:
    """完整性核查发现的问题。"""

    plugin_id: str
    version: str
    issue: str
    severity: str = "ERROR"

    def to_dict(self) -> dict:
        return {
            "pluginId": self.plugin_id,
            "version": self.version,
            "issue": self.issue,
            "severity": self.severity,
        }


class UpdateFeed(ABC):
    """更新订阅源抽象。

    生产实现：gRPC（protos/hot_update.proto 的 CheckUpdates）；
    调试实现：JsonFileUpdateFeed。
    """

    @abstractmethod
    def fetch_updates(self) -> List[AvailableUpdate]:
        """返回当前可用更新列表；失败抛 FeedException。"""


class CallbackUpdateFeed(UpdateFeed):
    """函数式订阅源适配器。"""

    def __init__(self, provider: Callable[[], List[AvailableUpdate]]) -> None:
        self._provider = provider

    def fetch_updates(self) -> List[AvailableUpdate]:
        return list(self._provider())


def new_inspection_plugin_id() -> str:
    """生成临时体检插件 ID（保证唯一且可识别）。"""
    return f"__inspect__{uuid.uuid4().hex}"
