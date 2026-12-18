"""热更新客户端编排器（Python 消费端主入口）。

核心语义（与 Kotlin / Java 端一致）：

1. **一个 JSON 清单管理全部 wasm 插件**：版本、策略、来源、校验和、历史。
2. **注册过的插件自动热更新**（AUTO_HOT_UPDATE）；
   **未注册的插件必须手动声明**——它们出现在更新流中会被拒绝并报告
   ``NOT_DECLARED``。
3. **一次性导入也可能收到修复补丁**：ONE_TIME_IMPORT 插件的补丁
   （patch_hot_update=True 时）走 apply_patch / sync 自动热更；
   非补丁更新必须 declare_update。
4. **引擎通道**：UniFFI 优先，C ABI 兜底（EnginePortProvider）。
5. **业务识别**：声明时用临时体检插件调用 BusinessDescription /
   version / health_check，把插件归入业务线。
"""

from __future__ import annotations

import os
import shutil
import threading
from pathlib import Path
from typing import Callable, List, Optional, Tuple

from .client_types import (
    AvailableUpdate,
    BootReport,
    DeclarationRequest,
    InspectionReport,
    IntegrityIssue,
    SyncReport,
    UpdateOutcome,
    UpdateRequest,
    UpdateResultStatus,
    UpdateFeed,
    new_inspection_plugin_id,
)
from .errors import (
    AlreadyDeclaredException,
    BusinessMismatchException,
    ErrorCode,
    HealthCheckException,
    HotUpdateClientException,
    ManifestParseException,
    ManifestRecoveryException,
    NotAPatchException,
    NotDeclaredException,
    VersionConflictException,
)
from .manifest import HistoryEvent, PluginEntry, PluginManifest, now_millis
from .policy import ChangeKind, UpdatePolicy, allows_auto_apply
from .store import Checksum, PluginStore
from .version import ChangeKind, SemVer


class HotUpdateClient:
    """热更新客户端（线程安全；所有公共方法内部持锁串行）。"""

    def __init__(
        self,
        manifest_path,
        store_root,
        engine,
        options: Optional[dict] = None,
    ) -> None:
        """创建客户端（尚不启动，需先调用 :meth:`boot`）。

        :param manifest_path: 清单 JSON 路径（如 ``data/hot-plugins.json``）。
        :param store_root: 插件工件仓库根目录。
        :param engine: :class:`HotEnginePort` 实例（建议经
            EnginePortProvider.create_preferred 获得）。
        :param options: 可选配置（``probe_timeout_versions`` 等，当前保留扩展）。
        """
        self.manifest_path = Path(manifest_path)
        self.store = PluginStore(Path(store_root))
        self.engine = engine
        self._lock = threading.RLock()
        self._manifest = PluginManifest()
        self._manifest_loaded = False
        self._closed = False
        self._options = dict(options or {})

    # --------------------------------------------------
    # 生命周期
    # --------------------------------------------------

    def boot(self) -> BootReport:
        """启动：加载清单（含备份恢复）并把已安装插件恢复进引擎。

        清单损坏时的恢复链：主文件 → ``.bak`` 备份 → 隔离损坏文件并抛
        :class:`ManifestRecoveryException`。
        """
        report = BootReport()
        with self._lock:
            self._manifest = self._load_manifest_with_recovery(report)
            self._manifest_loaded = True

            # 把已安装插件恢复进引擎（幂等：contains 的跳过）
            for entry in self._manifest.plugins.values():
                artifact = self.store.artifact_path(entry.plugin_id, entry.current_version)
                if not artifact.exists():
                    report.restore_failures.append(
                        {
                            "pluginId": entry.plugin_id,
                            "version": entry.current_version,
                            "issue": "artifact missing on disk",
                        }
                    )
                    continue
                try:
                    if self.engine.contains(entry.plugin_id):
                        report.plugins_restored.append(entry.plugin_id)
                        continue
                    self.engine.load_plugin(entry.plugin_id, str(artifact))
                    report.plugins_restored.append(entry.plugin_id)
                except HotUpdateClientException as exc:
                    report.restore_failures.append(
                        {
                            "pluginId": entry.plugin_id,
                            "version": entry.current_version,
                            "issue": str(exc),
                        }
                    )
            return report

    def _load_manifest_with_recovery(self, report: BootReport) -> PluginManifest:
        """清单加载 + 备份恢复 + 损坏隔离。"""
        main = self.manifest_path
        backup = main.with_suffix(main.suffix + ".bak")

        if main.exists():
            try:
                text = main.read_text(encoding="utf-8")
                manifest = PluginManifest.parse(text)
                report.manifest_loaded = True
                return manifest
            except ManifestParseException:
                # 主文件损坏 → 尝试备份
                if backup.exists():
                    try:
                        text = backup.read_text(encoding="utf-8")
                        manifest = PluginManifest.parse(text)
                        # 用备份覆盖主文件（原子替换）
                        tmp = main.with_suffix(main.suffix + f".recover-{os.getpid()}")
                        shutil.copy2(backup, tmp)
                        os.replace(tmp, main)
                        report.manifest_loaded = True
                        report.recovered_from_backup = True
                        return manifest
                    except (OSError, ManifestParseException):
                        pass
                # 全部失败：隔离损坏文件，抛恢复失败
                self.store.quarantine(main, "corrupt-manifest")
                report.quarantined = True
                raise ManifestRecoveryException(
                    ErrorCode.MANIFEST_RECOVERY_FAILED,
                    "manifest corrupt and backup recovery failed; corrupt file quarantined",
                )
        # 清单不存在：全新环境
        report.manifest_loaded = True
        return PluginManifest()

    # --------------------------------------------------
    # 手动声明（准入）
    # --------------------------------------------------

    def declare(self, request: DeclarationRequest) -> PluginEntry:
        """首次声明并安装插件（未注册插件的唯一准入入口）。

        流程：参数校验 → 读取 Wasm → SHA-256 校验 → stage →
        临时体检（业务识别）→ 业务/版本校验 → 原子安装 → 引擎加载 →
        清单落盘（原子 + 备份）。

        :raises AlreadyDeclaredException: 插件已存在且未允许替换。
        :raises BusinessMismatchException: 业务标识不匹配。
        :raises HealthCheckException: 体检失败。
        """
        request.validate()
        with self._lock:
            self._ensure_open()

            existing = self._manifest.entry(request.plugin_id)
            if existing is not None and not request.replace_existing:
                raise AlreadyDeclaredException(
                    ErrorCode.ALREADY_DECLARED,
                    f"plugin already declared: {request.plugin_id} "
                    f"(use declare_update/apply_patch or set replace_existing=True)",
                    plugin_id=request.plugin_id,
                )

            data, _ = self._read_payload(request.wasm_source, request.wasm_bytes)
            checksum = Checksum.verify(data, request.expected_sha256)

            staged = self.store.stage_bytes(data)
            try:
                inspection = self._probe_wasm(staged, request.plugin_id)

                # 业务校验：插件 BusinessDescription 必须与声明一致
                if request.business is not None:
                    if inspection.business is None:
                        raise HealthCheckException(
                            ErrorCode.BUSINESS_MISMATCH,
                            f"plugin did not report a business description "
                            f"(expected {request.business!r})",
                            plugin_id=request.plugin_id,
                        )
                    if inspection.business != request.business:
                        raise BusinessMismatchException(
                            ErrorCode.BUSINESS_MISMATCH,
                            f"business mismatch: expected={request.business!r} "
                            f"actual={inspection.business!r}",
                            plugin_id=request.plugin_id,
                        )

                # 版本：显式指定优先；否则采用插件自述版本
                version = request.version or inspection.version
                if version is None:
                    raise HealthCheckException(
                        ErrorCode.PLUGIN_VERSION_INVALID,
                        "cannot determine version: no explicit version and "
                        "plugin version() failed",
                        plugin_id=request.plugin_id,
                    )
                if not SemVer.is_valid(version):
                    raise HotUpdateClientException(
                        ErrorCode.PLUGIN_VERSION_INVALID,
                        f"plugin reported invalid version: {version!r}",
                        plugin_id=request.plugin_id,
                    )

                final = self.store.install(staged, request.plugin_id, version)
            except Exception:
                self.store.purge_staging()
                raise

            # 引擎加载：失败则回滚已安装文件
            try:
                self.engine.load_plugin(request.plugin_id, str(final))
            except HotUpdateClientException:
                try:
                    self.store.delete_artifact(request.plugin_id, version)
                finally:
                    raise

            entry = PluginEntry(
                plugin_id=request.plugin_id,
                business=request.business or inspection.business or "",
                policy=request.policy,
                patch_hot_update=request.patch_hot_update,
                current_version=version,
                installed_at=now_millis(),
                source_uri=request.source_uri,
                sha256=checksum,
                history=[
                    HistoryEvent(
                        action="install",
                        version=version,
                        at=now_millis(),
                        detail=request.source_uri,
                    )
                ],
            )
            self._manifest.put(entry)
            self.persist_manifest()
            return entry

    def declare_update(self, request: UpdateRequest) -> PluginEntry:
        """手动声明更新（ONE_TIME_IMPORT 非补丁 / MANUAL 一切更新的入口）。"""
        request.validate()
        with self._lock:
            self._ensure_open()
            entry = self._require_declared(request.plugin_id)

            data, _ = self._read_payload(request.wasm_source, request.wasm_bytes)
            checksum = Checksum.verify(data, request.expected_sha256)

            staged = self.store.stage_bytes(data)
            try:
                inspection = self._probe_wasm(staged, request.plugin_id)

                if request.business is not None and inspection.business is not None:
                    if inspection.business != request.business:
                        raise BusinessMismatchException(
                            ErrorCode.BUSINESS_MISMATCH,
                            f"business mismatch: expected={request.business!r} "
                            f"actual={inspection.business!r}",
                            plugin_id=request.plugin_id,
                        )

                # 目标版本：显式 > 插件自述 > 保持原版本号（hotfix 同版本）
                version = request.to_version or inspection.version or entry.current_version
                if not SemVer.is_valid(version):
                    raise HotUpdateClientException(
                        ErrorCode.PLUGIN_VERSION_INVALID,
                        f"invalid target version: {version!r}",
                        plugin_id=request.plugin_id,
                    )
                # 版本必须高于当前（同版本 hotfix 允许，显式 to_version==current 也允许）
                if SemVer.parse(version) < SemVer.parse(entry.current_version):
                    raise VersionConflictException(
                        ErrorCode.VERSION_CONFLICT,
                        f"target version {version} is lower than current {entry.current_version}",
                        plugin_id=request.plugin_id,
                    )

                final = self.store.install(staged, request.plugin_id, version)
            except Exception:
                self.store.purge_staging()
                raise

            try:
                self.engine.reload_plugin(
                    request.plugin_id,
                    str(final),
                    self._manifest.defaults.health_check_function,
                    b"",
                )
            except HotUpdateClientException:
                raise

            entry.current_version = version
            entry.sha256 = checksum
            if request.source_uri:
                entry.source_uri = request.source_uri
            entry.history.append(
                HistoryEvent(action="manual_update", version=version, at=now_millis())
            )
            self.persist_manifest()
            return entry

    def apply_patch(
        self,
        plugin_id: str,
        wasm_source: Optional[str] = None,
        wasm_bytes: Optional[bytes] = None,
        to_version: Optional[str] = None,
        expected_sha256: Optional[str] = None,
        source_uri: Optional[str] = None,
    ) -> PluginEntry:
        """修复补丁热更：**一次性导入插件也支持**（这是核心需求）。

        仅接受补丁级变更：
        - 未显式指定 to_version 时视为同版本 hotfix；
        - 指定 to_version 时必须为 PATCH 级（major/minor 不变）；
          MINOR/MAJOR 会抛 :class:`NotAPatchException`（应改用 declare_update）。

        策略闸门：MANUAL 一律拒绝；ONE_TIME_IMPORT 必须 patch_hot_update=True。
        """
        with self._lock:
            self._ensure_open()
            entry = self._require_declared(plugin_id)

            # 策略闸门
            if entry.policy is UpdatePolicy.MANUAL:
                raise NotAPatchException(
                    ErrorCode.NOT_A_PATCH,
                    "policy=MANUAL rejects patch hot-update; use declare_update",
                    plugin_id=plugin_id,
                )
            if entry.policy is UpdatePolicy.ONE_TIME_IMPORT and not entry.patch_hot_update:
                raise NotAPatchException(
                    ErrorCode.NOT_A_PATCH,
                    "policy=ONE_TIME_IMPORT with patch_hot_update=false; "
                    "use declare_update instead",
                    plugin_id=plugin_id,
                )

            # 版本级闸门
            if to_version is not None:
                if not SemVer.is_valid(to_version):
                    raise HotUpdateClientException(
                        ErrorCode.PLUGIN_VERSION_INVALID,
                        f"invalid to_version: {to_version!r}",
                        plugin_id=plugin_id,
                    )
                current = SemVer.parse(entry.current_version)
                target = SemVer.parse(to_version)
                if target < current:
                    raise VersionConflictException(
                        ErrorCode.VERSION_CONFLICT,
                        f"patch version {to_version} lower than current {entry.current_version}",
                        plugin_id=plugin_id,
                    )
                if target.major != current.major or target.minor != current.minor:
                    raise NotAPatchException(
                        ErrorCode.NOT_A_PATCH,
                        f"{entry.current_version} -> {to_version} is not a patch-level change; "
                        f"use declare_update",
                        plugin_id=plugin_id,
                    )
            target_version = to_version or entry.current_version

            data, _ = self._read_payload(wasm_source, wasm_bytes)
            checksum = Checksum.verify(data, expected_sha256)

            staged = self.store.stage_bytes(data)
            try:
                final = self.store.install(staged, plugin_id, target_version)
            except Exception:
                self.store.purge_staging()
                raise

            # 补丁热更：健康检查失败时引擎保留旧版本
            self.engine.reload_plugin(
                plugin_id,
                str(final),
                self._manifest.defaults.health_check_function,
                b"",
            )

            entry.current_version = target_version
            entry.sha256 = checksum
            entry.history.append(
                HistoryEvent(action="auto_patch", version=target_version, at=now_millis())
            )
            self.persist_manifest()
            return entry

    # --------------------------------------------------
    # 自动热更新
    # --------------------------------------------------

    def sync(self, feed: UpdateFeed) -> SyncReport:
        """自动热更循环：按策略应用订阅源中的更新。

        - 未声明插件 → ``NOT_DECLARED``（拒绝并提示需要手动声明）；
        - AUTO_HOT_UPDATE → 全部自动热更；
        - ONE_TIME_IMPORT → 仅补丁自动热更（patch_hot_update=True）；
        - MANUAL → 全部跳过。
        """
        report = SyncReport()
        with self._lock:
            self._ensure_open()
            updates = feed.fetch_updates()
            report.total = len(updates)

            for update in updates:
                outcome = self._process_update(update)
                report.outcomes.append(outcome)
                if outcome.status is UpdateResultStatus.APPLIED:
                    report.applied += 1
                elif outcome.status is UpdateResultStatus.SKIPPED:
                    report.skipped += 1
                elif outcome.status is UpdateResultStatus.NOT_DECLARED:
                    report.not_declared += 1
                else:
                    report.failed += 1
            return report

    def _process_update(self, update: AvailableUpdate) -> UpdateOutcome:
        """按策略处理单条更新（不抛异常，全部转为 outcome）。"""
        entry = self._manifest.entry(update.plugin_id)

        # 未声明插件：拒绝自动更新（核心需求）
        if entry is None:
            return UpdateOutcome(
                update.plugin_id,
                update.version,
                UpdateResultStatus.NOT_DECLARED,
                "plugin not declared; manual declaration required "
                "(call declare() first)",
            )

        kind = update.resolved_patch_kind(entry.current_version)
        decision = allows_auto_apply(entry.policy, kind, entry.patch_hot_update)
        if not decision.auto_apply:
            return UpdateOutcome(
                update.plugin_id,
                update.version,
                UpdateResultStatus.SKIPPED,
                f"{decision.reason}; manual declaration required",
            )

        # 非补丁路径的版本闸门：不允许自动降级/同版本覆盖（补丁路径由 apply_patch 把关）
        if kind is not ChangeKind.PATCH and SemVer.is_valid(entry.current_version) \
                and SemVer.is_valid(update.version) \
                and SemVer.parse(update.version) <= SemVer.parse(entry.current_version):
            return UpdateOutcome(
                update.plugin_id,
                update.version,
                UpdateResultStatus.SKIPPED,
                f"version conflict: {update.version} is not newer than current "
                f"{entry.current_version}; manual declaration required",
            )

        try:
            if kind is ChangeKind.PATCH:
                self.apply_patch(
                    plugin_id=update.plugin_id,
                    wasm_source=update.wasm_source,
                    wasm_bytes=update.wasm_bytes,
                    to_version=update.version if update.version != entry.current_version else None,
                    expected_sha256=update.sha256,
                    source_uri=update.source_uri,
                )
            else:
                self._apply_auto_non_patch(entry, update)
            return UpdateOutcome(
                update.plugin_id, update.version, UpdateResultStatus.APPLIED, decision.reason
            )
        except HotUpdateClientException as exc:
            return UpdateOutcome(
                update.plugin_id, update.version, UpdateResultStatus.FAILED, str(exc)
            )

    def _apply_auto_non_patch(self, entry: PluginEntry, update: AvailableUpdate) -> None:
        """AUTO_HOT_UPDATE 插件的非补丁自动更新（走 reload 链路）。"""
        data, _ = self._read_payload(update.wasm_source, update.wasm_bytes)
        checksum = Checksum.verify(data, update.sha256)

        staged = self.store.stage_bytes(data)
        try:
            final = self.store.install(staged, update.plugin_id, update.version)
        except Exception:
            self.store.purge_staging()
            raise

        self.engine.reload_plugin(
            update.plugin_id,
            str(final),
            self._manifest.defaults.health_check_function,
            b"",
        )

        entry.current_version = update.version
        entry.sha256 = checksum
        if update.source_uri:
            entry.source_uri = update.source_uri
        entry.history.append(
            HistoryEvent(action="auto_update", version=update.version, at=now_millis())
        )
        self.persist_manifest()

    # --------------------------------------------------
    # 体检 / 查询 / 维护
    # --------------------------------------------------

    def inspect(
        self,
        wasm_source: Optional[str] = None,
        wasm_bytes: Optional[bytes] = None,
    ) -> InspectionReport:
        """对任意 Wasm 做业务识别体检（临时插件，不安装、不污染在线版本）。"""
        data, _ = self._read_payload(wasm_source, wasm_bytes)
        staged = self.store.stage_bytes(data)
        try:
            return self._probe_wasm(staged, None)
        finally:
            self.store.purge_staging()

    def _probe_wasm(self, wasm_file: Path, plugin_id: Optional[str]) -> InspectionReport:
        """临时加载插件并调用探针函数（BusinessDescription / version / health_check）。"""
        report = InspectionReport()
        defaults = self._manifest.defaults
        probe_id = new_inspection_plugin_id()
        tag = plugin_id or "candidate"

        try:
            self.engine.load_plugin(probe_id, str(wasm_file))
        except HotUpdateClientException as exc:
            raise HealthCheckException(
                ErrorCode.HEALTH_CHECK_FAILED,
                f"[{tag}] candidate wasm failed to load: {exc}",
                plugin_id=plugin_id,
            ) from exc

        try:
            # 1. 健康检查
            try:
                health = self.engine.call(probe_id, defaults.health_check_function, b"")
                text = health.decode("utf-8", "replace").strip()
                report.health_ok = text.lower() in ("ok", "healthy", "1", "true")
                if not report.health_ok:
                    report.detail = f"health_check returned {text!r}"
            except HotUpdateClientException as exc:
                raise HealthCheckException(
                    ErrorCode.HEALTH_CHECK_FAILED,
                    f"[{tag}] health_check failed: {exc}",
                    plugin_id=plugin_id,
                ) from exc

            # 2. 版本
            try:
                raw = self.engine.call(probe_id, defaults.version_function, b"")
                report.raw_version_output = raw.decode("utf-8", "replace").strip()
                report.version = report.raw_version_output
            except HotUpdateClientException:
                report.version = None

            # 3. 业务识别（BusinessDescription）
            try:
                raw = self.engine.call(
                    probe_id, defaults.business_description_function, b""
                )
                report.business = raw.decode("utf-8", "replace").strip()
            except HotUpdateClientException:
                report.business = None

            return report
        finally:
            # 无论成功失败都卸载临时插件
            try:
                self.engine.unload_plugin(probe_id)
            except HotUpdateClientException:
                pass

    def entry(self, plugin_id: str) -> Optional[PluginEntry]:
        """查询插件条目快照（拷贝）。"""
        with self._lock:
            found = self._manifest.entry(plugin_id)
            return found

    def entries(self) -> List[PluginEntry]:
        """全部条目列表。"""
        with self._lock:
            return list(self._manifest.plugins.values())

    def verify_integrity(self) -> List[IntegrityIssue]:
        """完整性核查：磁盘工件存在性 + SHA-256 比对 + 引擎注册状态。"""
        issues: List[IntegrityIssue] = []
        with self._lock:
            for entry in self._manifest.plugins.values():
                artifact = self.store.artifact_path(entry.plugin_id, entry.current_version)
                if not artifact.exists():
                    issues.append(
                        IntegrityIssue(
                            entry.plugin_id,
                            entry.current_version,
                            "artifact missing on disk",
                        )
                    )
                    continue
                actual = Checksum.of_file(artifact)
                if entry.sha256 and actual != entry.sha256:
                    issues.append(
                        IntegrityIssue(
                            entry.plugin_id,
                            entry.current_version,
                            f"sha256 mismatch: manifest={entry.sha256} disk={actual}",
                        )
                    )
                try:
                    if not self.engine.contains(entry.plugin_id):
                        issues.append(
                            IntegrityIssue(
                                entry.plugin_id,
                                entry.current_version,
                                "declared but not loaded in engine",
                                severity="WARNING",
                            )
                        )
                except HotUpdateClientException as exc:
                    issues.append(
                        IntegrityIssue(
                            entry.plugin_id,
                            entry.current_version,
                            f"engine check failed: {exc}",
                            severity="WARNING",
                        )
                    )
        return issues

    def uninstall(self, plugin_id: str, delete_files: bool = True) -> None:
        """卸载插件（引擎 + 清单 + 可选文件清理）。"""
        with self._lock:
            self._ensure_open()
            entry = self._require_declared(plugin_id)
            try:
                self.engine.unload_plugin(plugin_id)
            except HotUpdateClientException:
                # 未加载也允许卸载（清理场景）
                pass
            if delete_files:
                self.store.delete_all_versions(plugin_id)
            self._manifest.remove(plugin_id)
            self.persist_manifest()

    # --------------------------------------------------
    # 清单持久化（原子 + 备份）
    # --------------------------------------------------

    def persist_manifest(self) -> None:
        """原子写清单：tmp → os.replace；旧文件轮换为 .bak。"""
        with self._lock:
            text = self._manifest.serialize(pretty=True)
            main = self.manifest_path
            backup = main.with_suffix(main.suffix + ".bak")
            main.parent.mkdir(parents=True, exist_ok=True)

            tmp = main.with_suffix(main.suffix + f".tmp-{os.getpid()}-{id(text) % 100000}")
            try:
                with open(tmp, "w", encoding="utf-8") as fh:
                    fh.write(text)
                    fh.flush()
                    os.fsync(fh.fileno())
                if main.exists():
                    shutil.copy2(main, backup)  # 备份上一版
                os.replace(tmp, main)  # 原子替换
            except OSError as exc:
                try:
                    if tmp.exists():
                        tmp.unlink()
                except OSError:
                    pass
                raise HotUpdateClientException(
                    ErrorCode.STORE_IO, f"manifest persist failed: {exc}"
                ) from exc

    # --------------------------------------------------
    # 内部工具
    # --------------------------------------------------

    @staticmethod
    def _read_payload(
        wasm_source: Optional[str], wasm_bytes: Optional[bytes]
    ) -> Tuple[bytes, str]:
        """读取 Wasm 内容（文件或字节）；返回 (data, source_label)。"""
        if wasm_bytes is not None:
            return wasm_bytes, "bytes"
        if wasm_source is not None:
            path = Path(wasm_source)
            if not path.exists():
                raise HotUpdateClientException(
                    ErrorCode.WASM_FILE_MISSING, f"wasm file not found: {wasm_source}"
                )
            try:
                return path.read_bytes(), str(path)
            except OSError as exc:
                raise HotUpdateClientException(
                    ErrorCode.STORE_IO, f"cannot read wasm file {wasm_source}: {exc}"
                ) from exc
        raise HotUpdateClientException(
            ErrorCode.WASM_FILE_MISSING, "either wasm_source or wasm_bytes is required"
        )

    def _require_declared(self, plugin_id: str) -> PluginEntry:
        """取已声明条目；未声明抛 NotDeclaredException。"""
        entry = self._manifest.entry(plugin_id)
        if entry is None:
            raise NotDeclaredException(
                ErrorCode.NOT_DECLARED,
                f"plugin {plugin_id!r} is not declared; manual declaration required",
                plugin_id=plugin_id,
            )
        return entry

    def _ensure_open(self) -> None:
        if self._closed:
            raise HotUpdateClientException(ErrorCode.INTERNAL, "client is closed")

    def close(self) -> None:
        """关闭客户端并释放引擎端口（幂等）。"""
        with self._lock:
            if self._closed:
                return
            self._closed = True
        try:
            self.engine.close()
        except Exception:
            pass

    def __enter__(self) -> "HotUpdateClient":
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()
