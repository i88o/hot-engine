"""插件工件仓库（Python 消费端）。

目录布局::

    <store_root>/
      plugins/<plugin_id>/<version>/plugin.wasm
      staging/<random>.wasm            # 下载暂存（校验通过后原子安装）
      quarantine/<timestamp>-<name>    # 校验失败或损坏工件的隔离区

安全约束：

- 插件 ID 与版本必须匹配白名单正则，杜绝 ``../`` 路径穿越；
- 安装为「stage → 校验 → os.replace 原子改名」，中途崩溃不会产生半成品；
- SHA-256 校验贯穿下载、安装与完整性核查。
"""

from __future__ import annotations

import hashlib
import os
import re
import shutil
import tempfile
import threading
import uuid
from pathlib import Path
from typing import List, Optional, Tuple

from .errors import (
    ChecksumMismatchException,
    ErrorCode,
    HotUpdateClientException,
    StoreIOException,
)

#: 合法插件 ID：字母数字开头，允许 ``._-``，1-64 字符
ID_PATTERN = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")
#: 合法版本号：SemVer（含可选 v 前缀与 pre-release/build 段）
VERSION_PATTERN = re.compile(
    r"^v?\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$"
)

_CHUNK_SIZE = 1 << 20  # 1 MiB


class Checksum:
    """SHA-256 校验工具。"""

    @staticmethod
    def of_bytes(data: bytes) -> str:
        """计算字节内容的 SHA-256 十六进制（小写）。"""
        return hashlib.sha256(data).hexdigest()

    @staticmethod
    def of_file(path: Path) -> str:
        """流式计算文件 SHA-256 十六进制（小写）。"""
        digest = hashlib.sha256()
        try:
            with open(path, "rb") as fh:
                while True:
                    chunk = fh.read(_CHUNK_SIZE)
                    if not chunk:
                        break
                    digest.update(chunk)
        except OSError as exc:
            raise StoreIOException(ErrorCode.STORE_IO, f"cannot read {path}: {exc}") from exc
        return digest.hexdigest()

    @staticmethod
    def verify(data: bytes, expected: Optional[str]) -> str:
        """校验字节内容 SHA-256；期望值非空且不匹配时抛异常。返回实际校验和。"""
        actual = Checksum.of_bytes(data)
        if expected:
            expected_norm = expected.strip().lower()
            if actual != expected_norm:
                raise ChecksumMismatchException(
                    ErrorCode.CHECKSUM_MISMATCH,
                    f"sha256 mismatch: expected={expected_norm} actual={actual}",
                )
        return actual


class PluginStore:
    """插件工件仓库（线程安全）。"""

    def __init__(self, root: Path) -> None:
        self.root = Path(root)
        self._lock = threading.Lock()
        self._ensure_layout()

    # --------------------------------------------------
    # 布局
    # --------------------------------------------------

    def _ensure_layout(self) -> None:
        """初始化目录结构。"""
        try:
            (self.root / "plugins").mkdir(parents=True, exist_ok=True)
            (self.root / "staging").mkdir(parents=True, exist_ok=True)
            (self.root / "quarantine").mkdir(parents=True, exist_ok=True)
        except OSError as exc:
            raise StoreIOException(
                ErrorCode.STORE_IO, f"cannot create store layout at {self.root}: {exc}"
            ) from exc

    @staticmethod
    def _validate_id(plugin_id: str) -> str:
        if not plugin_id or not ID_PATTERN.match(plugin_id):
            raise HotUpdateClientException(
                ErrorCode.PLUGIN_ID_INVALID,
                f"invalid plugin id: {plugin_id!r} (must match {ID_PATTERN.pattern})",
            )
        return plugin_id

    @staticmethod
    def _validate_version(version: str) -> str:
        if not version or not VERSION_PATTERN.match(version):
            raise HotUpdateClientException(
                ErrorCode.PLUGIN_VERSION_INVALID,
                f"invalid version: {version!r}",
            )
        return version

    def plugin_dir(self, plugin_id: str, version: str) -> Path:
        """返回某版本插件的安装目录（含参数校验）。"""
        self._validate_id(plugin_id)
        self._validate_version(version)
        return self.root / "plugins" / plugin_id / version

    def artifact_path(self, plugin_id: str, version: str) -> Path:
        """返回某版本插件的 wasm 工件路径。"""
        return self.plugin_dir(plugin_id, version) / "plugin.wasm"

    # --------------------------------------------------
    # 安装
    # --------------------------------------------------

    def stage_bytes(self, data: bytes) -> Path:
        """把字节内容写入 staging 目录并返回暂存路径。"""
        staging = self.root / "staging"
        target = staging / f"{uuid.uuid4().hex}.wasm"
        try:
            with open(target, "wb") as fh:
                fh.write(data)
                fh.flush()
                os.fsync(fh.fileno())
        except OSError as exc:
            raise StoreIOException(ErrorCode.STORE_IO, f"staging write failed: {exc}") from exc
        return target

    def install(self, staged: Path, plugin_id: str, version: str) -> Path:
        """把暂存文件原子安装到 ``plugins/<id>/<version>/plugin.wasm``。

        :param staged: staging 中的暂存文件。
        :param plugin_id: 插件 ID。
        :param version: 目标版本。
        :return: 最终工件路径。
        """
        self._validate_id(plugin_id)
        self._validate_version(version)
        if not staged.exists():
            raise StoreIOException(ErrorCode.STORE_IO, f"staged file missing: {staged}")

        target_dir = self.plugin_dir(plugin_id, version)
        final = target_dir / "plugin.wasm"

        with self._lock:
            try:
                target_dir.mkdir(parents=True, exist_ok=True)
                # os.replace 在同文件系统上是原子操作
                os.replace(staged, final)
                # 目录 fsync 尽力而为
                dir_fd = os.open(target_dir, os.O_RDONLY)
                try:
                    os.fsync(dir_fd)
                finally:
                    os.close(dir_fd)
            except OSError as exc:
                raise StoreIOException(
                    ErrorCode.STORE_IO,
                    f"atomic install failed for {plugin_id}@{version}: {exc}",
                ) from exc
        return final

    def install_bytes(self, data: bytes, plugin_id: str, version: str) -> Path:
        """便捷方法：字节内容直接 stage + install。"""
        staged = self.stage_bytes(data)
        try:
            return self.install(staged, plugin_id, version)
        except Exception:
            self._cleanup_quiet(staged)
            raise

    # --------------------------------------------------
    # 查询 / 清理
    # --------------------------------------------------

    def installed_sha256(self, plugin_id: str, version: str) -> Optional[str]:
        """读取已安装工件的 SHA-256；工件缺失返回 None。"""
        path = self.artifact_path(plugin_id, version)
        if not path.exists():
            return None
        return Checksum.of_file(path)

    def installed_versions(self, plugin_id: str) -> List[str]:
        """列出某插件已安装的全部版本（SemVer 字符串，按名称排序）。"""
        self._validate_id(plugin_id)
        base = self.root / "plugins" / plugin_id
        if not base.exists():
            return []
        return sorted(child.name for child in base.iterdir() if (child / "plugin.wasm").exists())

    def delete_artifact(self, plugin_id: str, version: str) -> None:
        """删除某版本工件目录。"""
        target_dir = self.plugin_dir(plugin_id, version)
        with self._lock:
            if target_dir.exists():
                shutil.rmtree(target_dir, ignore_errors=False)

    def delete_all_versions(self, plugin_id: str) -> int:
        """删除某插件全部版本目录，返回删除的版本数。"""
        self._validate_id(plugin_id)
        base = self.root / "plugins" / plugin_id
        if not base.exists():
            return 0
        count = 0
        with self._lock:
            for child in sorted(base.iterdir()):
                if child.is_dir():
                    shutil.rmtree(child, ignore_errors=True)
                    count += 1
            try:
                base.rmdir()
            except OSError:
                pass
        return count

    def quarantine(self, source: Path, reason: str) -> Optional[Path]:
        """把可疑文件移动到隔离区（重命名避免冲突），返回隔离路径。"""
        quarantine = self.root / "quarantine"
        if not source.exists():
            return None
        safe_reason = re.sub(r"[^A-Za-z0-9._-]", "_", reason)[:40] or "unknown"
        target = quarantine / f"{safe_reason}-{uuid.uuid4().hex[:8]}-{source.name}"
        try:
            shutil.move(str(source), str(target))
        except OSError:
            return None
        return target

    @staticmethod
    def _cleanup_quiet(path: Path) -> None:
        try:
            if path.exists():
                path.unlink()
        except OSError:
            pass

    def purge_staging(self) -> int:
        """清空 staging 目录，返回清理的文件数。"""
        staging = self.root / "staging"
        count = 0
        with self._lock:
            for child in staging.iterdir():
                try:
                    if child.is_file():
                        child.unlink()
                        count += 1
                    elif child.is_dir():
                        shutil.rmtree(child, ignore_errors=True)
                        count += 1
                except OSError:
                    continue
        return count
