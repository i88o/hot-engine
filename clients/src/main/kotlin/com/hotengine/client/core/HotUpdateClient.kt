package com.hotengine.client.core

import com.hotengine.client.engine.HotEnginePort
import com.hotengine.client.errors.BusinessMismatchException
import com.hotengine.client.errors.ChecksumMismatchException
import com.hotengine.client.errors.ConflictException
import com.hotengine.client.errors.EngineOperationException
import com.hotengine.client.errors.ErrorCode
import com.hotengine.client.errors.InvalidInputException
import com.hotengine.client.errors.InvalidVersionException
import com.hotengine.client.errors.ManifestIoException
import com.hotengine.client.errors.ManifestParseException
import com.hotengine.client.errors.ManifestRecoveryException
import com.hotengine.client.errors.NotDeclaredException
import com.hotengine.client.errors.PluginExistsException
import com.hotengine.client.errors.PluginNotFoundException
import com.hotengine.client.errors.StoreException
import com.hotengine.client.manifest.HistoryEvent
import com.hotengine.client.manifest.ManifestDefaults
import com.hotengine.client.manifest.PluginEntry
import com.hotengine.client.manifest.PluginManifest
import com.hotengine.client.policy.UpdatePolicy
import com.hotengine.client.store.Checksum
import com.hotengine.client.store.PluginStore
import com.hotengine.client.version.ChangeKind
import com.hotengine.client.version.SemVer
import java.io.IOException
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.time.Instant
import java.util.UUID
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/**
 * 消费端热更新客户端（总编排器）。
 *
 * ## 职责
 * 1. **JSON 清单管理**：一个 `hot-plugins.json` 统一记录所有 Wasm 插件
 *    （版本、策略、来源、SHA-256、安装位置、审计历史），全程原子写入 + 备份恢复；
 * 2. **手动声明准入**：没注册过的插件必须先 `declare()` 手动声明，
 *    未声明插件出现在更新流中会被拒绝并明确提示（NOT_DECLARED）；
 * 3. **自动热更新**：注册为 [UpdatePolicy.AUTO_HOT_UPDATE] 的插件，
 *    由 `sync(feed)` 自动应用新版本（含补丁），健康检查失败自动保留旧版本；
 * 4. **一次性导入的补丁热更**：[UpdatePolicy.ONE_TIME_IMPORT] 的插件不参与自动更新，
 *    但修复补丁（PATCH）默认仍自动热更；非补丁更新必须重新手动声明；
 * 5. **业务识别**：加载前用插件的 `BusinessDescription` / `version` / `health_check`
 *    做「体检」，防止拿错业务包、防止坏包污染引擎；
 * 6. **完整性核查**：SHA-256 校验、路径穿越防护、文件-引擎一致性检查。
 *
 * ## 热更新管线（任何更新路径共用）
 * ```
 * 解析来源 → SHA-256 校验 → 暂存(stage) → 体检(临时插件, 不影响在线版本)
 *   → 安装工件(原子移动) → 引擎 reload(健康检查+原子切换, 失败保留旧版本)
 *   → 更新清单(原子写入+备份) → 清理暂存
 * ```
 *
 * ## 线程模型
 * 所有变更操作在内部 [ReentrantLock] 下串行；`call()` 不加锁，可在热更期间并发调用
 * （引擎保证在途请求继续使用旧版本）。
 *
 * @param manifestFile 清单 JSON 文件路径
 * @param storeRoot 插件工件仓库根目录
 * @param engine 引擎端口（UniFFI 优先；C ABI 兜底）
 * @param options 可调参数
 */
class HotUpdateClient @JvmOverloads constructor(
    val manifestFile: Path,
    storeRoot: Path,
    private val engine: HotEnginePort,
    private val options: ClientOptions = ClientOptions(),
) : AutoCloseable {

    private val store: PluginStore = PluginStore(storeRoot, options.maxWasmBytes)

    /** 清单工作副本（仅持锁修改）。 */
    private var manifest: PluginManifest = PluginManifest.empty()

    private val lock = ReentrantLock()

    private val storeRootPath: Path = storeRoot

    private val defaults: ManifestDefaults
        get() = manifest.defaults

    // --------------------------------------------------
    // 启动与恢复
    // --------------------------------------------------

    /**
     * 启动客户端：加载清单（含备份恢复），并把清单中已安装的插件恢复进引擎。
     *
     * 恢复策略：
     * - 引擎已有该插件 → 跳过（alreadyLoaded）；
     * - 引擎没有 → 用 `load_plugin` 重新加载；失败只记录，不中断其他插件。
     *
     * @throws ManifestRecoveryException 主清单与备份都损坏时抛出（进入隔离状态，需人工介入）。
     */
    fun boot(): BootReport = lock.withLock {
        Files.createDirectories(manifestFile.toAbsolutePath().parent ?: Path.of("."))

        val (loadedManifest, corrupted) = loadManifestWithRecovery()
        manifest = loadedManifest

        if (corrupted != null && options.reconcileOnBoot) {
            // 恢复自备份时，确保落盘一份干净的清单。
            persistManifestLocked()
        }

        if (!options.reconcileOnBoot) {
            return BootReport(0, emptyList(), emptyList())
        }

        val already = mutableListOf<String>()
        val failures = mutableListOf<RestoreFailure>()
        var restored = 0

        for (entry in manifest.entries.values) {
            val installedVersion = entry.installedVersion ?: continue
            val artifact = resolveArtifactFile(entry)
            if (artifact == null) {
                failures.add(
                    RestoreFailure(
                        entry.id,
                        installedVersion,
                        "installed artifact missing: ${entry.installedPath}",
                    )
                )
                continue
            }

            if (engine.contains(entry.id)) {
                already.add(entry.id)
                continue
            }

            try {
                engine.loadPlugin(entry.id, artifact.toString())
                restored++
            } catch (e: EngineOperationException) {
                failures.add(RestoreFailure(entry.id, installedVersion, e.message ?: e.toString()))
                appendHistoryLocked(
                    entry.id,
                    HistoryEvent(
                        at = now(),
                        action = "boot_reconcile",
                        fromVersion = null,
                        toVersion = installedVersion,
                        result = HistoryEvent.RESULT_FAILURE,
                        detail = e.message,
                    ),
                )
            }
        }

        if (failures.isNotEmpty()) {
            persistManifestLocked()
        }

        BootReport(restored, already, failures)
    }

    /**
     * 读取清单；主文件损坏时尝试备份，仍失败则把损坏文件改名隔离后抛出。
     *
     * @return 清单 + 被隔离的损坏文件路径（若有）
     */
    private fun loadManifestWithRecovery(): Pair<PluginManifest, Path?> {
        val primaryExists = Files.exists(manifestFile)
        val backupFile = backupPath()

        if (primaryExists) {
            try {
                return PluginManifest.parse(readText(manifestFile)) to null
            } catch (e: Exception) {
                if (!Files.exists(backupFile)) {
                    throw ManifestRecoveryException(
                        "manifest corrupted and no backup available: ${e.message} " +
                            "(file quarantined; start with a fresh manifest or restore manually)",
                        e,
                    )
                }
                // 先隔离损坏文件，防止下次启动再次踩坑。
                val quarantined = quarantineCorruptFile()
                return try {
                    PluginManifest.parse(readText(backupFile)) to quarantined
                } catch (backupError: Exception) {
                    throw ManifestRecoveryException(
                        "manifest and backup are both corrupted " +
                            "(primary: ${e.message}; backup: ${backupError.message}); " +
                            "manual recovery required",
                        backupError,
                    )
                }
            }
        }

        if (Files.exists(backupFile)) {
            try {
                return PluginManifest.parse(readText(backupFile)) to null
            } catch (e: Exception) {
                throw ManifestRecoveryException(
                    "manifest missing and backup corrupted: ${e.message}", e
                )
            }
        }

        // 全新安装：写入空清单。
        manifest = PluginManifest.empty()
        persistManifestLocked()
        return manifest to null
    }

    private fun readText(file: Path): String = try {
        String(Files.readAllBytes(file), StandardCharsets.UTF_8)
    } catch (e: IOException) {
        throw ManifestIoException("failed to read manifest $file", e)
    }

    private fun quarantineCorruptFile(): Path {
        val target = manifestFile.resolveSibling(
            manifestFile.fileName.toString() + ".corrupt-" + UUID.randomUUID().toString().substring(0, 8)
        )
        try {
            Files.move(manifestFile, target, StandardCopyOption.REPLACE_EXISTING)
        } catch (e: IOException) {
            throw ManifestIoException("failed to quarantine corrupt manifest", e)
        }
        return target
    }

    private fun backupPath(): Path =
        manifestFile.resolveSibling(manifestFile.fileName.toString() + ".bak")

    // --------------------------------------------------
    // 手动声明（准入）
    // --------------------------------------------------

    /**
     * 首次手动声明并安装插件（准入的唯一入口）。
     *
     * 流程：SHA-256 校验 → 暂存 → 体检（临时插件识别业务/版本/健康）→ 安装工件
     * → 引擎正式加载 → 写入清单。
     *
     * @throws PluginExistsException 已存在且未开启 replaceExisting
     * @throws ChecksumMismatchException SHA-256 与期望不符
     * @throws BusinessMismatchException 业务标识与声明不符（严格模式下）
     * @throws EngineOperationException 加载或健康检查失败
     */
    fun declare(request: DeclarationRequest): PluginEntry = lock.withLock {
        validatePluginId(request.pluginId)

        if (manifest.entries.containsKey(request.pluginId) && !request.replaceExisting) {
            throw PluginExistsException(
                "plugin '${request.pluginId}' already exists; pass replaceExisting=true to replace it"
            )
        }

        if (request.replaceExisting && manifest.entries.containsKey(request.pluginId)) {
            removeEntryLocked(request.pluginId, deleteFiles = true)
        }

        val resolved = resolveSource(request.wasmSource, request.wasmBytes, request.expectedSha256)
        val staged = try {
            store.stage(resolved.bytes, request.expectedSha256)
        } catch (e: ChecksumMismatchException) {
            throw e
        }

        // 体检：临时加载，不影响在线插件。
        val inspection = inspectStagedLocked(staged)

        val business = request.business
        if (options.strictBusinessCheck && business != null &&
            inspection.business != null && !inspection.business.equals(business, ignoreCase = false)
        ) {
            throw BusinessMismatchException(
                "plugin '${request.pluginId}' reports business '${inspection.business}' " +
                    "but declaration expects '$business'",
                expected = business,
                actual = inspection.business,
            )
        }

        val version = resolveDeclaredVersion(request.version, inspection, request.pluginId)

        val artifact = store.install(request.pluginId, version, staged)

        try {
            engine.loadPlugin(request.pluginId, artifact.path.toString())
        } catch (e: EngineOperationException) {
            // 加载失败：回滚工件，不留垃圾。
            store.deleteArtifact(request.pluginId, version)
            throw e
        }

        val now = now()
        val entry = PluginEntry(
            id = request.pluginId,
            business = business ?: inspection.business,
            version = version,
            updatePolicy = request.updatePolicy,
            patchHotUpdate = request.patchHotUpdate,
            sourceUri = request.sourceUri,
            sourceSha256 = staged.sha256,
            installedVersion = version,
            installedPath = relativeArtifactPath(request.pluginId, version),
            installedSha256 = staged.sha256,
            declaredAt = now,
            updatedAt = now,
            history = listOf(
                HistoryEvent(
                    at = now,
                    action = "install",
                    fromVersion = null,
                    toVersion = version,
                    result = HistoryEvent.RESULT_SUCCESS,
                    detail = "business=${inspection.business}",
                )
            ),
        )

        manifest = manifest.copy(entries = LinkedHashMap(manifest.entries).apply {
            put(entry.id, entry)
        })
        persistManifestLocked()
        entry
    }

    /**
     * 手动声明更新（ONE_TIME_IMPORT 的非补丁更新、MANUAL 的一切更新都走这里）。
     *
     * @throws PluginNotFoundException 插件未声明
     */
    fun declareUpdate(request: UpdateRequest): PluginEntry = lock.withLock {
        val entry = requireEntryLocked(request.pluginId)
        applyUpdateLocked(
            entry = entry,
            wasmSource = request.wasmSource,
            wasmBytes = request.wasmBytes,
            expectedSha256 = request.expectedSha256,
            sourceUri = request.sourceUri,
            toVersion = request.toVersion,
            business = request.business,
            changeKind = null, // 手动路径不做补丁限制
            historyAction = "manual_update",
        )
    }

    // --------------------------------------------------
    // 自动热更新
    // --------------------------------------------------

    /**
     * 修复补丁热更（一次性导入插件的关键能力）。
     *
     * - [toVersion] 为空：视为同版本 hotfix（内容变了、版本号不变），按 PATCH 处理；
     * - [toVersion] 非空：必须是 SemVer PATCH 级别的升级，否则抛 [ConflictException]
     *   并提示改用 [declareUpdate]；
     * - 策略闸门：AUTO 直接放行；ONE_TIME_IMPORT 需要 `patchHotUpdate=true`；
     *   MANUAL 一律要求手动声明（[NotDeclaredException]）。
     */
    fun applyPatch(
        pluginId: String,
        wasmSource: Path? = null,
        wasmBytes: ByteArray? = null,
        toVersion: String? = null,
        expectedSha256: String? = null,
        sourceUri: String? = null,
    ): PluginEntry = lock.withLock {
        val entry = requireEntryLocked(pluginId)

        val changeKind: ChangeKind = if (toVersion == null) {
            ChangeKind.PATCH
        } else {
            val current = SemVer.parseOrNull(entry.installedVersion ?: entry.version)
                ?: throw InvalidVersionException(
                    "installed version '${entry.installedVersion ?: entry.version}' is not semver"
                )
            val target = SemVer.parse(toVersion)
            if (target <= current) {
                throw ConflictException(
                    "target version $target is not newer than current $current"
                )
            }
            val kind = target.changeKindFrom(current)
            if (kind != ChangeKind.PATCH) {
                throw ConflictException(
                    "version change $current -> $target is $kind, not a fix patch; " +
                        "use declareUpdate() for non-patch updates"
                )
            }
            kind
        }

        val decision = entry.updatePolicy.allowsAutoApply(changeKind, entry.patchHotUpdate)
        if (!decision.allowed) {
            throw NotDeclaredException(
                "plugin '${entry.id}' patch rejected by policy: ${decision.reason}"
            )
        }

        applyUpdateLocked(
            entry = entry,
            wasmSource = wasmSource,
            wasmBytes = wasmBytes,
            expectedSha256 = expectedSha256,
            sourceUri = sourceUri,
            toVersion = toVersion,
            business = null,
            changeKind = changeKind,
            historyAction = "auto_patch",
        )
    }

    /**
     * 自动热更新主循环：从订阅源拉取可用更新，按策略自动应用。
     *
     * 策略行为：
     * - AUTO_HOT_UPDATE：补丁 / MINOR / MAJOR 全部自动应用；
     * - ONE_TIME_IMPORT：仅自动应用修复补丁（`patchHotUpdate=true` 时），
     *   其余标记 SKIPPED 并提示需要手动声明；
     * - MANUAL：全部 SKIPPED，提示需要手动声明；
     * - 清单中不存在的插件 ID：SKIPPED（NOT_DECLARED）——「没注册过的不自动动，等手动声明」。
     *
     * 单条更新失败不影响其余更新。
     */
    fun sync(feed: UpdateFeed): SyncReport = lock.withLock {
        val applied = mutableListOf<UpdateOutcome>()
        val skipped = mutableListOf<UpdateOutcome>()
        val failed = mutableListOf<UpdateOutcome>()

        for (update in feed.availableUpdates()) {
            val entry = manifest.entries[update.pluginId]
            if (entry == null) {
                skipped.add(
                    UpdateOutcome(
                        update.pluginId,
                        update.version,
                        UpdateResultStatus.SKIPPED,
                        null,
                        "plugin is not declared/registered; manual declaration required " +
                            "(declare() or declareUpdate())",
                    )
                )
                continue
            }

            val changeKind = resolveChangeKind(entry, update)
            if (changeKind == null) {
                skipped.add(
                    UpdateOutcome(
                        update.pluginId,
                        update.version,
                        UpdateResultStatus.SKIPPED,
                        null,
                        "target version already applied or invalid",
                    )
                )
                continue
            }

            val decision = entry.updatePolicy.allowsAutoApply(changeKind, entry.patchHotUpdate)
            if (!decision.allowed) {
                skipped.add(
                    UpdateOutcome(
                        update.pluginId,
                        update.version,
                        UpdateResultStatus.SKIPPED,
                        changeKind,
                        decision.reason,
                    )
                )
                continue
            }

            try {
                applyUpdateLocked(
                    entry = entry,
                    wasmSource = update.wasmSource,
                    wasmBytes = update.wasmBytes,
                    expectedSha256 = update.sha256,
                    sourceUri = update.sourceUri,
                    toVersion = update.version,
                    business = null,
                    changeKind = changeKind,
                    historyAction = if (changeKind == ChangeKind.PATCH) "auto_patch" else "auto_update",
                )
                applied.add(UpdateOutcome(update.pluginId, update.version, UpdateResultStatus.APPLIED, changeKind))
            } catch (e: HotUpdateClientException) {
                failed.add(
                    UpdateOutcome(
                        update.pluginId,
                        update.version,
                        UpdateResultStatus.FAILED,
                        changeKind,
                        "${e.code}: ${e.message}",
                    )
                )
            }
        }

        SyncReport(applied, skipped, failed)
    }

    /** 计算相对当前清单的变化类型；目标版本已应用或不可解析时返回 null。 */
    private fun resolveChangeKind(entry: PluginEntry, update: AvailableUpdate): ChangeKind? {
        val current = SemVer.parseOrNull(entry.installedVersion ?: entry.version)
        val target = SemVer.parseOrNull(update.version)

        if (update.isPatch == true && target == null) {
            // 显式补丁且版本号不可解析：按 hotfix 处理。
            return ChangeKind.PATCH
        }
        if (target == null) {
            return null
        }
        if (current != null) {
            if (target == current) {
                // 同版本：若内容不同且显式标记补丁，按 hotfix。
                return if (update.isPatch == true) ChangeKind.PATCH else null
            }
            if (target < current) {
                return null // 已回退或旧版本，忽略
            }
            return target.changeKindFrom(current)
        }
        return null
    }

    // --------------------------------------------------
    // 热更新管线（共用）
    // --------------------------------------------------

    /**
     * 共用热更管线：校验 → 暂存 → 体检 → 安装 → 引擎 reload → 更新清单。
     * 任何一步失败都会清理工件与暂存，旧版本不受影响。
     */
    private fun applyUpdateLocked(
        entry: PluginEntry,
        wasmSource: Path?,
        wasmBytes: ByteArray?,
        expectedSha256: String?,
        sourceUri: String?,
        toVersion: String?,
        business: String?,
        changeKind: ChangeKind?,
        historyAction: String,
    ): PluginEntry {
        val resolved = resolveSource(wasmSource, wasmBytes, expectedSha256)
        val staged = store.stage(resolved.bytes, expectedSha256)

        val inspection = inspectStagedLocked(staged)

        // 严格业务校验：防止同 ID 的错误业务包热替换上线版本。
        if (options.strictBusinessCheck && entry.business != null &&
            inspection.business != null && inspection.business != entry.business
        ) {
            throw BusinessMismatchException(
                "candidate for '${entry.id}' reports business '${inspection.business}' " +
                    "but manifest records '${entry.business}'",
                expected = entry.business,
                actual = inspection.business,
            )
        }
        if (business != null && inspection.business != null && business != inspection.business) {
            throw BusinessMismatchException(
                "candidate for '${entry.id}' reports business '${inspection.business}' " +
                    "but request expects '$business'",
                expected = business,
                actual = inspection.business,
            )
        }

        val currentVersion = entry.installedVersion ?: entry.version
        val targetVersion = toVersion
            ?: SemVer.parseOrNull(inspection.version)?.toString()
            ?: currentVersion

        val artifact = store.install(entry.id, targetVersion, staged)

        try {
            engine.reloadPlugin(entry.id, artifact.path.toString(), defaults.healthCheckFunction, ByteArray(0))
        } catch (e: EngineOperationException) {
            // 候选版本被引擎拒绝（健康检查失败等）：删除新工件，保留旧版本。
            if (targetVersion != currentVersion) {
                store.deleteArtifact(entry.id, targetVersion)
            }
            appendHistoryLocked(
                entry.id,
                HistoryEvent(
                    at = now(),
                    action = historyAction,
                    fromVersion = currentVersion,
                    toVersion = targetVersion,
                    result = HistoryEvent.RESULT_FAILURE,
                    detail = e.message,
                ),
            )
            persistManifestLocked()
            throw e
        }

        // 成功：更新清单条目。
        val updated = entry.copy(
            version = targetVersion,
            installedVersion = targetVersion,
            installedPath = relativeArtifactPath(entry.id, targetVersion),
            installedSha256 = staged.sha256,
            sourceSha256 = staged.sha256,
            sourceUri = sourceUri ?: entry.sourceUri,
            updatedAt = now(),
        )

        appendHistoryLocked(
            entry.id,
            HistoryEvent(
                at = now(),
                action = historyAction,
                fromVersion = currentVersion,
                toVersion = targetVersion,
                result = HistoryEvent.RESULT_SUCCESS,
                detail = "sha256=${staged.sha256}",
            ),
        )

        manifest = manifest.copy(entries = LinkedHashMap(manifest.entries).apply {
            put(entry.id, updated)
        })

        // 清理旧版本工件。
        if (!options.keepOldVersions && currentVersion != targetVersion) {
            try {
                store.deleteArtifact(entry.id, currentVersion)
            } catch (_: StoreException) {
                // 清理失败不影响热更结果。
            }
        }

        persistManifestLocked()
        return updated
    }

    /**
     * 对暂存 Wasm 做「体检」：临时加载到引擎（独立临时 ID），依次调用
     * `BusinessDescription` / `version` / `health_check`，结束后立即卸载。
     * 全程不触碰在线插件。
     */
    private fun inspectStagedLocked(staged: PluginStore.StagedArtifact): InspectionReport {
        val tempId = "__inspect__" + UUID.randomUUID().toString().replace("-", "")
        var business: String? = null
        var version: String? = null
        var healthOk = false

        try {
            engine.loadPlugin(tempId, staged.path.toString())
        } catch (e: EngineOperationException) {
            throw EngineOperationException(
                "candidate wasm failed to load (invalid or corrupt): ${e.message}",
                ErrorCode.ENGINE_LOAD_FAILED,
                e,
            )
        }

        try {
            business = try {
                String(engine.call(tempId, defaults.businessFunction), StandardCharsets.UTF_8)
            } catch (e: EngineOperationException) {
                null
            }

            version = try {
                String(engine.call(tempId, defaults.versionFunction), StandardCharsets.UTF_8)
            } catch (e: EngineOperationException) {
                null
            }

            healthOk = try {
                engine.call(tempId, defaults.healthCheckFunction).isNotEmpty()
            } catch (e: EngineOperationException) {
                false
            }
        } finally {
            try {
                engine.unloadPlugin(tempId)
            } catch (e: EngineOperationException) {
                // 临时插件卸载失败不应阻断主流程；真实引擎在进程退出时会释放。
            }
        }

        return InspectionReport(
            business = business?.takeIf { it.isNotBlank() },
            version = version?.takeIf { it.isNotBlank() },
            healthOk = healthOk,
            sizeBytes = staged.sizeBytes,
            sha256 = staged.sha256,
        )
    }

    // --------------------------------------------------
    // 查询与维护
    // --------------------------------------------------

    /** 对任意 Wasm 做体检（业务识别），不安装、不上线。 */
    fun inspect(wasmSource: Path? = null, wasmBytes: ByteArray? = null): InspectionReport = lock.withLock {
        val resolved = resolveSource(wasmSource, wasmBytes, null)
        val staged = store.stage(resolved.bytes, null)
        try {
            inspectStagedLocked(staged)
        } finally {
            try {
                Files.deleteIfExists(staged.path)
            } catch (_: IOException) {
            }
        }
    }

    /** 卸载并移除插件（引擎 + 清单 + 工件）。 */
    fun uninstall(pluginId: String, deleteFiles: Boolean = true): Unit = lock.withLock {
        requireEntryLocked(pluginId)
        removeEntryLocked(pluginId, deleteFiles)
    }

    private fun removeEntryLocked(pluginId: String, deleteFiles: Boolean) {
        if (engine.contains(pluginId)) {
            engine.unloadPlugin(pluginId)
        }
        if (deleteFiles) {
            store.deleteAllVersions(pluginId)
        }
        val entries = LinkedHashMap(manifest.entries)
        entries.remove(pluginId)
        manifest = manifest.copy(entries = entries)
        persistManifestLocked()
    }

    /** 完整性核查：文件存在性、SHA-256 漂移、引擎在线状态、版本一致性。 */
    fun verifyIntegrity(): List<IntegrityIssue> = lock.withLock {
        val issues = mutableListOf<IntegrityIssue>()
        for (entry in manifest.entries.values) {
            val installedVersion = entry.installedVersion ?: continue
            val artifact = resolveArtifactFile(entry)
            if (artifact == null || !Files.isRegularFile(artifact)) {
                issues.add(
                    IntegrityIssue(
                        entry.id, IntegrityIssue.FILE_MISSING,
                        "installed artifact missing: ${entry.installedPath}",
                    )
                )
                continue
            }
            val actual = Checksum.ofFile(artifact).value
            if (entry.installedSha256 != null && !actual.equals(entry.installedSha256, ignoreCase = true)) {
                issues.add(
                    IntegrityIssue(
                        entry.id, IntegrityIssue.CHECKSUM_DRIFT,
                        "artifact sha256 changed on disk: manifest=${entry.installedSha256}, actual=$actual",
                    )
                )
            }
            if (!engine.contains(entry.id)) {
                issues.add(
                    IntegrityIssue(
                        entry.id, IntegrityIssue.ENGINE_MISSING,
                        "plugin is not loaded in engine",
                    )
                )
            }
            if (entry.version != installedVersion) {
                issues.add(
                    IntegrityIssue(
                        entry.id, IntegrityIssue.VERSION_MISMATCH,
                        "manifest version ${entry.version} != installed $installedVersion",
                    )
                )
            }
        }
        issues
    }

    /** 查询插件条目（不存在返回 null）。 */
    fun entry(pluginId: String): PluginEntry? = lock.withLock { manifest.entries[pluginId] }

    /** 全部条目（快照）。 */
    fun entries(): List<PluginEntry> = lock.withLock {
        manifest.entries.values.toList()
    }

    /** 清单快照。 */
    fun manifestSnapshot(): PluginManifest = lock.withLock { manifest }

    /** 引擎端口（供高级用途直接调用插件函数）。 */
    fun enginePort(): HotEnginePort = engine

    /** 插件仓库根目录。 */
    fun storeRoot(): Path = storeRootPath

    override fun close() {
        try {
            // 正常关闭时同步落盘清单：让 .bak 备份始终可得，供下次 boot 恢复。
            lock.withLock { persistManifestLocked() }
        } catch (_: Exception) {
            // close 不向外抛异常；落盘失败由下次操作兜底。
        } finally {
            engine.close()
        }
    }

    // --------------------------------------------------
    // 内部工具
    // --------------------------------------------------

    private fun requireEntryLocked(pluginId: String): PluginEntry =
        manifest.entries[pluginId]
            ?: throw PluginNotFoundException(
                "plugin '$pluginId' is not declared; call declare() first " +
                    "(unregistered plugins are never auto-managed)"
            )

    private fun appendHistoryLocked(pluginId: String, event: HistoryEvent) {
        val current = manifest.entries[pluginId] ?: return
        val history = (current.history + event).takeLast(options.manifestHistoryLimit)
        manifest = manifest.copy(entries = LinkedHashMap(manifest.entries).apply {
            put(pluginId, current.copy(history = history))
        })
    }

    /** 清单原子写入：先轮换备份（.bak），再 tmp + ATOMIC_MOVE 落盘。 */
    private fun persistManifestLocked() {
        val marked = manifest.copy(updatedAt = now())
        manifest = marked

        val backup = backupPath()
        try {
            if (Files.exists(manifestFile)) {
                val tmpBak = manifestFile.resolveSibling(backup.fileName.toString() + ".tmp")
                Files.copy(manifestFile, tmpBak, StandardCopyOption.REPLACE_EXISTING)
                Files.move(tmpBak, backup, StandardCopyOption.REPLACE_EXISTING)
            }

            val tmp = manifestFile.resolveSibling(manifestFile.fileName.toString() + ".tmp")
            Files.writeString(tmp, marked.serialize(pretty = true), StandardCharsets.UTF_8)
            try {
                Files.move(tmp, manifestFile, StandardCopyOption.ATOMIC_MOVE)
            } catch (_: java.nio.file.AtomicMoveNotSupportedException) {
                Files.move(tmp, manifestFile, StandardCopyOption.REPLACE_EXISTING)
            }
        } catch (e: IOException) {
            throw ManifestIoException("failed to persist manifest ${manifestFile}", e)
        }
    }

    private class ResolvedSource(val bytes: ByteArray)

    /** 解析来源（文件/字节二选一），读取内容并校验 SHA-256。 */
    private fun resolveSource(wasmSource: Path?, wasmBytes: ByteArray?, expectedSha256: String?): ResolvedSource {
        if ((wasmSource == null) == (wasmBytes == null)) {
            throw InvalidInputException(
                "exactly one of wasmSource / wasmBytes must be provided"
            )
        }
        val bytes = if (wasmSource != null) {
            if (!Files.isRegularFile(wasmSource)) {
                throw InvalidInputException("wasm source is not a regular file: $wasmSource")
            }
            val size = try {
                Files.size(wasmSource)
            } catch (e: IOException) {
                throw StoreException("failed to stat wasm source", e)
            }
            if (size > options.maxWasmBytes) {
                throw InvalidInputException(
                    "wasm size $size exceeds limit ${options.maxWasmBytes}"
                )
            }
            try {
                Files.readAllBytes(wasmSource)
            } catch (e: IOException) {
                throw StoreException("failed to read wasm source", e)
            }
        } else {
            wasmBytes!!
        }

        if (bytes.isEmpty()) {
            throw InvalidInputException("wasm content must not be empty")
        }

        val expected = Checksum.normalize(expectedSha256)
        if (expected != null) {
            val actual = Checksum.sha256(bytes).value
            if (expected != actual) {
                throw ChecksumMismatchException(
                    "wasm checksum mismatch: expected $expected but was $actual",
                    expected = expected,
                    actual = actual,
                )
            }
        }

        return ResolvedSource(bytes)
    }

    private fun resolveDeclaredVersion(
        declared: String?,
        inspection: InspectionReport,
        pluginId: String,
    ): String {
        if (declared != null) {
            SemVer.parse(declared) // 校验格式；parse 失败抛 InvalidVersionException
            val reported = SemVer.parseOrNull(inspection.version)
            if (reported != null && reported.toString() != SemVer.parse(declared).toString()) {
                throw ConflictException(
                    "plugin '$pluginId' reports version '${inspection.version}' " +
                        "but declaration says '$declared'"
                )
            }
            return SemVer.parse(declared).toString()
        }
        val reported = SemVer.parseOrNull(inspection.version)
            ?: throw InvalidInputException(
                "plugin '$pluginId' did not report a parseable version " +
                    "('${inspection.version}'); provide an explicit version"
            )
        return reported.toString()
    }

    private fun resolveArtifactFile(entry: PluginEntry): Path? {
        val installedPath = entry.installedPath ?: return null
        val path = storeRootPath.resolve(installedPath)
        return if (Files.isRegularFile(path)) path else null
    }

    private fun relativeArtifactPath(pluginId: String, version: String): String =
        "plugins/$pluginId/$version/${PluginStore.PLUGIN_FILE_NAME}"

    private fun validatePluginId(pluginId: String) {
        if (pluginId.isBlank() || !pluginId.matches(Regex("^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$"))) {
            throw InvalidInputException(
                "invalid plugin id '$pluginId': allowed [A-Za-z0-9][A-Za-z0-9._-]{0,63}"
            )
        }
        if (pluginId.contains("..") || pluginId.contains('/') || pluginId.contains('\\')) {
            throw com.hotengine.client.errors.PathTraversalException(
                "plugin id '$pluginId' contains traversal sequence"
            )
        }
    }

    /** 统一时间源（UTC ISO-8601），便于测试注入。 */
    internal fun now(): String = Instant.now().toString().substring(0, 19) + "Z"

    companion object {
        /** 声明请求构建器（Java 友好）。 */
        @JvmStatic
        fun declareBuilder(pluginId: String, policy: UpdatePolicy): DeclarationRequest.Builder =
            DeclarationRequest.builder(pluginId, policy)

        /** 更新请求构建器（Java 友好）。 */
        @JvmStatic
        fun updateBuilder(pluginId: String): UpdateRequest.Builder = UpdateRequest.builder(pluginId)
    }
}

/** Kotlin 侧 sync 抛出的业务异常基类别名（便于 import）。 */
typealias HotUpdateClientException = com.hotengine.client.errors.HotUpdateClientException
