"""插件清单模型（Python 消费端）。

清单是「一个 JSON 文件管理全部 wasm 插件」的载体，
schemaVersion 固定为 1，字段与 Kotlin / Java 端完全一致::

    {
      "schemaVersion": 1,
      "defaults": {
        "healthCheckFunction": "health_check",
        "versionFunction": "version",
        "businessDescriptionFunction": "BusinessDescription"
      },
      "plugins": {
        "<pluginId>": {
          "pluginId": "coupon",
          "business": "Coupon",
          "policy": "AUTO_HOT_UPDATE",
          "patchHotUpdate": true,
          "currentVersion": "1.0.0",
          "installedAt": 1765000000000,
          "sourceUri": "file:///wasm/coupon-1.0.0.wasm",
          "sha256": "…",
          "history": [
            {"action": "install", "version": "1.0.0", "at": 1765000000000, "detail": null}
          ]
        }
      }
    }
"""

from __future__ import annotations

import time
from dataclasses import dataclass, field
from typing import Dict, List, Optional

from .errors import ErrorCode, HotUpdateClientException, ManifestParseException
from .json_utils import StrictJson, StrictJsonParseException
from .policy import UpdatePolicy
from .store import ID_PATTERN, VERSION_PATTERN

#: 清单 schema 版本
SCHEMA_VERSION = 1


def now_millis() -> int:
    """当前 Unix 时间（毫秒），用于历史事件时间戳。"""
    return int(time.time() * 1000)


@dataclass
class ManifestDefaults:
    """探针函数名默认值（与用户插件约定一致）。"""

    health_check_function: str = "health_check"
    version_function: str = "version"
    business_description_function: str = "BusinessDescription"

    def to_json(self) -> Dict[str, str]:
        return {
            "healthCheckFunction": self.health_check_function,
            "versionFunction": self.version_function,
            "businessDescriptionFunction": self.business_description_function,
        }

    @staticmethod
    def from_json(value: Optional[Dict]) -> "ManifestDefaults":
        """从 JSON 对象还原；缺省字段回落到默认值。"""
        if value is None:
            return ManifestDefaults()
        return ManifestDefaults(
            health_check_function=StrictJson.require_str(
                value.get("healthCheckFunction", "health_check"), "defaults.healthCheckFunction"
            ),
            version_function=StrictJson.require_str(
                value.get("versionFunction", "version"), "defaults.versionFunction"
            ),
            business_description_function=StrictJson.require_str(
                value.get("businessDescriptionFunction", "BusinessDescription"),
                "defaults.businessDescriptionFunction",
            ),
        )


@dataclass
class HistoryEvent:
    """清单历史事件（审计用）。

    :param action: 动作：install / manual_update / auto_patch / auto_update / boot_reconcile。
    :param version: 动作后的版本。
    :param at: Unix 时间（毫秒）。
    :param detail: 附加说明（可空）。
    """

    action: str
    version: str
    at: int
    detail: Optional[str] = None

    def to_json(self) -> Dict:
        return {"action": self.action, "version": self.version, "at": self.at, "detail": self.detail}

    @staticmethod
    def from_json(value: Dict) -> "HistoryEvent":
        try:
            return HistoryEvent(
                action=StrictJson.require_str(value.get("action"), "history.action"),
                version=StrictJson.require_str(value.get("version"), "history.version"),
                at=int(value.get("at", 0)),
                detail=StrictJson.optional_str(value.get("detail"), "history.detail"),
            )
        except StrictJsonParseException as exc:
            raise ManifestParseException(ErrorCode.MANIFEST_PARSE, str(exc)) from exc


@dataclass
class PluginEntry:
    """清单中的单个插件条目。"""

    plugin_id: str
    business: str
    policy: UpdatePolicy
    patch_hot_update: bool
    current_version: str
    installed_at: int
    source_uri: Optional[str] = None
    sha256: Optional[str] = None
    history: List[HistoryEvent] = field(default_factory=list)

    def to_json(self) -> Dict:
        return {
            "pluginId": self.plugin_id,
            "business": self.business,
            "policy": self.policy.value,
            "patchHotUpdate": self.patch_hot_update,
            "currentVersion": self.current_version,
            "installedAt": self.installed_at,
            "sourceUri": self.source_uri,
            "sha256": self.sha256,
            "history": [event.to_json() for event in self.history],
        }

    @staticmethod
    def from_json(value: Dict) -> "PluginEntry":
        """从 JSON 对象还原条目；结构与 ID/版本合法性校验失败抛清单异常。"""
        try:
            plugin_id = StrictJson.require_str(value.get("pluginId"), "pluginId")
            if not ID_PATTERN.match(plugin_id):
                raise StrictJsonParseException(f"invalid pluginId: {plugin_id!r}")
            version = StrictJson.require_str(value.get("currentVersion"), "currentVersion")
            if not VERSION_PATTERN.match(version):
                raise StrictJsonParseException(f"invalid currentVersion: {version!r}")
            policy_value = StrictJson.require_str(value.get("policy"), "policy")
            try:
                policy = UpdatePolicy.from_wire(policy_value)
            except ValueError as exc:
                raise StrictJsonParseException(str(exc)) from exc
            history = [
                HistoryEvent.from_json(item)
                for item in StrictJson.require_list(value.get("history", []), "history")
            ]
            return PluginEntry(
                plugin_id=plugin_id,
                business=StrictJson.optional_str(value.get("business"), "business") or "",
                policy=policy,
                patch_hot_update=bool(value.get("patchHotUpdate", True)),
                current_version=version,
                installed_at=int(value.get("installedAt", 0)),
                source_uri=StrictJson.optional_str(value.get("sourceUri"), "sourceUri"),
                sha256=StrictJson.optional_str(value.get("sha256"), "sha256"),
                history=history,
            )
        except StrictJsonParseException as exc:
            raise ManifestParseException(
                ErrorCode.MANIFEST_PARSE, f"bad plugin entry: {exc}"
            ) from exc


class PluginManifest:
    """全部插件的清单（JSON 管理）。"""

    def __init__(
        self,
        defaults: Optional[ManifestDefaults] = None,
        plugins: Optional[Dict[str, PluginEntry]] = None,
    ) -> None:
        self.defaults = defaults or ManifestDefaults()
        self.plugins: Dict[str, PluginEntry] = plugins if plugins is not None else {}

    # --------------------------------------------------
    # 解析 / 序列化
    # --------------------------------------------------

    @staticmethod
    def parse(text: str) -> "PluginManifest":
        """从 JSON 文本解析清单。

        :raises ManifestParseException: schema / 结构不合法。
        """
        try:
            root = StrictJson.parse(text)
        except StrictJsonParseException as exc:
            raise ManifestParseException(ErrorCode.MANIFEST_PARSE, str(exc)) from exc
        if not isinstance(root, dict):
            raise ManifestParseException(ErrorCode.MANIFEST_PARSE, "manifest root must be an object")

        schema = root.get("schemaVersion")
        if schema != SCHEMA_VERSION:
            raise ManifestParseException(
                ErrorCode.MANIFEST_PARSE,
                f"unsupported schemaVersion: {schema!r} (expected {SCHEMA_VERSION})",
            )

        try:
            plugins_raw = StrictJson.require_list(root.get("plugins", []), "plugins")
        except StrictJsonParseException as exc:
            raise ManifestParseException(ErrorCode.MANIFEST_PARSE, str(exc)) from exc

        manifest = PluginManifest(
            defaults=ManifestDefaults.from_json(root.get("defaults")),
        )
        for item in plugins_raw:
            entry = PluginEntry.from_json(item)
            if entry.plugin_id in manifest.plugins:
                raise ManifestParseException(
                    ErrorCode.MANIFEST_PARSE,
                    f"duplicate plugin in manifest: {entry.plugin_id}",
                )
            manifest.plugins[entry.plugin_id] = entry
        return manifest

    def to_dict(self) -> Dict:
        """序列化为 JSON 兼容 dict。"""
        return {
            "schemaVersion": SCHEMA_VERSION,
            "defaults": self.defaults.to_json(),
            "plugins": [entry.to_json() for entry in self.plugins.values()],
        }

    def serialize(self, pretty: bool = True) -> str:
        """序列化为 JSON 文本。"""
        return StrictJson.serialize(self.to_dict(), pretty=pretty)

    # --------------------------------------------------
    # 操作
    # --------------------------------------------------

    def entry(self, plugin_id: str) -> Optional[PluginEntry]:
        """查询条目；不存在返回 None。"""
        return self.plugins.get(plugin_id)

    def put(self, entry: PluginEntry) -> None:
        """新增或覆盖条目。"""
        self.plugins[entry.plugin_id] = entry

    def remove(self, plugin_id: str) -> bool:
        """移除条目；返回是否确实存在过。"""
        return self.plugins.pop(plugin_id, None) is not None
