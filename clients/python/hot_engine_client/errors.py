"""错误码与异常体系（Python 消费端）。

错误码与 Kotlin 端 :code:`com.hotengine.client.errors.ErrorCode` 保持一致，
便于跨端日志与告警对齐。
"""

from __future__ import annotations

from enum import Enum
from typing import Optional


class ErrorCode(Enum):
    """统一错误码。"""

    PLUGIN_ID_INVALID = "PLUGIN_ID_INVALID"
    PLUGIN_VERSION_INVALID = "PLUGIN_VERSION_INVALID"
    WASM_FILE_MISSING = "WASM_FILE_MISSING"
    CHECKSUM_MISMATCH = "CHECKSUM_MISMATCH"
    ALREADY_DECLARED = "ALREADY_DECLARED"
    NOT_DECLARED = "NOT_DECLARED"
    NOT_INSTALLED = "NOT_INSTALLED"
    BUSINESS_MISMATCH = "BUSINESS_MISMATCH"
    HEALTH_CHECK_FAILED = "HEALTH_CHECK_FAILED"
    VERSION_CONFLICT = "VERSION_CONFLICT"
    NOT_A_PATCH = "NOT_A_PATCH"
    MANIFEST_PARSE = "MANIFEST_PARSE"
    MANIFEST_RECOVERY_FAILED = "MANIFEST_RECOVERY_FAILED"
    STORE_IO = "STORE_IO"
    ENGINE_ERROR = "ENGINE_ERROR"
    FEED_ERROR = "FEED_ERROR"
    CONCURRENCY = "CONCURRENCY"
    INTERNAL = "INTERNAL"


class HotUpdateClientException(Exception):
    """消费端统一异常基类。

    :param code: 结构化错误码（:class:`ErrorCode`）。
    :param message: 人类可读描述。
    :param plugin_id: 相关插件 ID（可选）。
    :param cause: 底层原因异常（可选）。
    """

    def __init__(
        self,
        code: ErrorCode,
        message: str,
        plugin_id: Optional[str] = None,
        cause: Optional[BaseException] = None,
    ) -> None:
        self.code = code
        self.plugin_id = plugin_id
        super().__init__(message)
        if cause is not None:
            self.__cause__ = cause

    def __str__(self) -> str:
        prefix = f"[{self.code.value}]"
        if self.plugin_id:
            prefix += f" plugin={self.plugin_id}"
        return f"{prefix} {super().__str__()}"


class ManifestParseException(HotUpdateClientException):
    """清单 JSON 解析失败（结构或字段不合法）。"""


class ManifestRecoveryException(HotUpdateClientException):
    """清单损坏且备份恢复失败（损坏文件已被隔离 quarantine）。"""


class ChecksumMismatchException(HotUpdateClientException):
    """SHA-256 校验不匹配。"""


class NotDeclaredException(HotUpdateClientException):
    """插件未声明（准入被拒绝）。"""


class BusinessMismatchException(HotUpdateClientException):
    """业务标识校验失败。"""


class HealthCheckException(HotUpdateClientException):
    """插件体检失败（version / health_check 调用异常）。"""


class NotAPatchException(HotUpdateClientException):
    """对非补丁更新调用了补丁通道（应改用 declare_update）。"""


class AlreadyDeclaredException(HotUpdateClientException):
    """重复声明（除非显式 replace_existing）。"""


class VersionConflictException(HotUpdateClientException):
    """版本冲突（目标版本不高于当前版本）。"""


class EngineException(HotUpdateClientException):
    """引擎操作失败（load / reload / call / unload）。"""


class FeedException(HotUpdateClientException):
    """更新订阅源失败。"""


class StoreIOException(HotUpdateClientException):
    """插件工件仓库读写失败。"""
