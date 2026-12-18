"""SemVer 2.0.0 版本解析、比较与变更类型（Python 消费端）。

与 Kotlin 端 :code:`com.hotengine.client.version.SemVer` 语义一致：
严格解析、pre-release 优先级、PATCH/MINOR/MAJOR 变更推断。
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from enum import Enum
from functools import total_ordering
from typing import Optional, Tuple

# SemVer 2.0.0 官方正则（简化：接受可选 v 前缀）
_SEMVER_RE = re.compile(
    r"^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)"
    r"(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?"
    r"(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$"
)

# 纯数字 pre-release 段用于数值比较
_NUMERIC_RE = re.compile(r"^\d+$")


class ChangeKind(Enum):
    """版本变更类型。"""

    PATCH = "PATCH"
    MINOR = "MINOR"
    MAJOR = "MAJOR"


@total_ordering
@dataclass(frozen=True, order=False)
class SemVer:
    """语义化版本。

    :param major: 主版本。
    :param minor: 次版本。
    :param patch: 修订号。
    :param prerelease: pre-release 段（如 ``beta.1``），可为 None。
    :param build: 构建元数据（不参与比较），可为 None。
    """

    major: int
    minor: int
    patch: int
    prerelease: Optional[str] = None
    build: Optional[str] = None

    _IDENT_KEY = re.compile(r"[0-9A-Za-z-]+")

    @staticmethod
    def parse(text: str) -> "SemVer":
        """严格解析；失败抛 :class:`ValueError`。

        >>> SemVer.parse("1.2.3")
        SemVer(major=1, minor=2, patch=3, prerelease=None, build=None)
        >>> SemVer.parse("v2.0.0-rc.1+build.5").prerelease
        'rc.1'
        """
        if text is None:
            raise ValueError("version must not be None")
        match = _SEMVER_RE.fullmatch(text.strip())
        if match is None:
            raise ValueError(f"invalid semver: {text!r}")
        major, minor, patch = int(match.group(1)), int(match.group(2)), int(match.group(3))
        prerelease = match.group(4)
        build = match.group(5)
        return SemVer(major, minor, patch, prerelease, build)

    @staticmethod
    def is_valid(text: str) -> bool:
        """快速判断字符串是否为合法 SemVer。"""
        try:
            SemVer.parse(text)
            return True
        except (ValueError, AttributeError):
            return False

    def _identifiers(self) -> Tuple[str, ...]:
        return tuple(self.prerelease.split(".")) if self.prerelease else ()

    def _cmp_key(self):
        """排序键：核心三元组 + pre-release 优先级。

        有 pre-release 的版本低于同核心版本的无 pre-release 版本；
        pre-release 段逐个比较：纯数字段按数值，混合段按 ASCII，数字段 < 非数字段。
        """
        core = (self.major, self.minor, self.patch)
        if not self.prerelease:
            return (core, 1, ())  # 正式版本 > pre-release
        idents = []
        for ident in self.prerelease.split("."):
            if _NUMERIC_RE.match(ident):
                # 数字段优先级最低层标记 0；长度前缀防数值位数问题
                idents.append((0, len(ident), int(ident), ""))
            else:
                idents.append((1, 0, 0, ident))
        return (core, 0, tuple(idents))

    def __lt__(self, other: object) -> bool:
        if not isinstance(other, SemVer):
            return NotImplemented
        return self._cmp_key() < other._cmp_key()

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, SemVer):
            return NotImplemented
        # build 元数据不参与相等判断
        return (self.major, self.minor, self.patch, self.prerelease) == (
            other.major,
            other.minor,
            other.patch,
            other.prerelease,
        )

    def __hash__(self) -> int:
        return hash((self.major, self.minor, self.patch, self.prerelease))

    def __str__(self) -> str:
        text = f"{self.major}.{self.minor}.{self.patch}"
        if self.prerelease:
            text += f"-{self.prerelease}"
        return text


def change_kind_from(old: str, new: str) -> ChangeKind:
    """推断从 ``old`` 到 ``new`` 的变更类型；版本无法解析时按 MAJOR 处理。

    :raises ValueError: 当 new 不是合法 SemVer。
    """
    old_v = SemVer.parse(old)
    new_v = SemVer.parse(new)
    if new_v.major != old_v.major:
        return ChangeKind.MAJOR
    if new_v.minor != old_v.minor:
        return ChangeKind.MINOR
    return ChangeKind.PATCH
