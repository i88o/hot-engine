"""更新策略模型（Python 消费端）。

策略语义（与 Kotlin / Java 端一致）：

- ``AUTO_HOT_UPDATE``：注册过的插件，sync 订阅源时自动热更新。
- ``ONE_TIME_IMPORT``：一次性导入；不参与常规自动更新，
  但修复补丁（fix patch）默认仍然自动热更（patch_hot_update=True 时）。
- ``MANUAL``：一切更新都必须手动声明。
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from typing import Optional

from .version import ChangeKind


class UpdatePolicy(Enum):
    """插件更新策略（JSON 序列化值与 Kotlin 端一致）。"""

    AUTO_HOT_UPDATE = "AUTO_HOT_UPDATE"
    ONE_TIME_IMPORT = "ONE_TIME_IMPORT"
    MANUAL = "MANUAL"

    @staticmethod
    def from_wire(value: str) -> "UpdatePolicy":
        """从 JSON 字符串还原策略；未知值抛 :class:`ValueError`。"""
        for policy in UpdatePolicy:
            if policy.value == value:
                return policy
        raise ValueError(f"unknown update policy: {value!r}")


@dataclass(frozen=True)
class PolicyDecision:
    """策略判定结果。

    :param auto_apply: 是否允许自动应用（无需手动声明）。
    :param reason: 判定理由（便于审计日志）。
    """

    auto_apply: bool
    reason: str


def allows_auto_apply(
    policy: UpdatePolicy,
    change_kind: Optional[ChangeKind],
    patch_hot_update: bool,
) -> PolicyDecision:
    """给定策略与变更类型，判定是否允许自动热更。

    规则：
    1. ``AUTO_HOT_UPDATE`` → 一律自动；
    2. ``ONE_TIME_IMPORT`` → 仅补丁变更且 patch_hot_update 开启时自动；
    3. ``MANUAL`` → 一律手动。
    """
    if policy is UpdatePolicy.AUTO_HOT_UPDATE:
        return PolicyDecision(True, "policy=AUTO_HOT_UPDATE applies everything")
    if policy is UpdatePolicy.ONE_TIME_IMPORT:
        if change_kind is ChangeKind.PATCH and patch_hot_update:
            return PolicyDecision(
                True, "policy=ONE_TIME_IMPORT applies fix patches (patch_hot_update=true)"
            )
        if change_kind is ChangeKind.PATCH:
            return PolicyDecision(
                False, "policy=ONE_TIME_IMPORT skips patches (patch_hot_update=false)"
            )
        return PolicyDecision(
            False, f"policy=ONE_TIME_IMPORT skips non-patch updates (kind={change_kind})"
        )
    return PolicyDecision(False, "policy=MANUAL requires explicit declaration")
