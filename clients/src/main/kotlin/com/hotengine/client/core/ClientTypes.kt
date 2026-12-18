package com.hotengine.client.core

import com.hotengine.client.policy.UpdatePolicy
import com.hotengine.client.version.ChangeKind
import java.nio.file.Path

/**
 * 客户端可调参数。
 *
 * @param maxWasmBytes 单个 Wasm 文件大小上限（防误导入超大文件）
 * @param strictBusinessCheck 声明/更新时是否用插件的 `BusinessDescription` 严格校验业务标识
 * @param reconcileOnBoot 启动时是否把清单中已安装但引擎缺失的插件自动重新加载
 * @param manifestHistoryLimit 清单中每个插件保留的历史事件上限（防止无限增长）
 * @param keepOldVersions 更新成功后是否保留旧版本工件（false = 删除，节省空间）
 */
data class ClientOptions(
    val maxWasmBytes: Long = com.hotengine.client.store.PluginStore.DEFAULT_MAX_WASM_BYTES,
    val strictBusinessCheck: Boolean = true,
    val reconcileOnBoot: Boolean = true,
    val manifestHistoryLimit: Int = 50,
    val keepOldVersions: Boolean = false,
) {
    init {
        require(maxWasmBytes > 0) { "maxWasmBytes must be positive" }
        require(manifestHistoryLimit >= 0) { "manifestHistoryLimit must be >= 0" }
    }
}

// --------------------------------------------------
// 声明请求（手动声明 = 唯一的插件准入入口）
// --------------------------------------------------

/**
 * 首次声明（安装）插件请求。
 *
 * 「没注册过的插件必须手动声明」——这是本客户端的第一道门：
 * 只有走 [com.hotengine.client.core.HotUpdateClient.declare] 的插件才会进入清单并获得引擎托管。
 *
 * @param pluginId 插件唯一 ID（`[A-Za-z0-9][A-Za-z0-9._-]{0,63}`）
 * @param updatePolicy 更新策略：AUTO_HOT_UPDATE / ONE_TIME_IMPORT / MANUAL
 * @param wasmSource Wasm 文件路径（与 [wasmBytes] 二选一）
 * @param wasmBytes Wasm 字节内容（与 [wasmSource] 二选一）
 * @param version 目标版本号；为空时询问插件的 `version` 函数
 * @param business 期望业务标识；非空时与插件的 `BusinessDescription` 返回值严格比对
 * @param patchHotUpdate 一次性导入策略下是否允许自动热更修复补丁
 * @param sourceUri 来源 URI（审计字段，可选）
 * @param expectedSha256 期望的 SHA-256（可选；提供则强校验）
 * @param replaceExisting 是否允许替换已存在的插件（默认拒绝重复声明）
 */
class DeclarationRequest(
    val pluginId: String,
    val updatePolicy: UpdatePolicy,
    val wasmSource: Path? = null,
    val wasmBytes: ByteArray? = null,
    val version: String? = null,
    val business: String? = null,
    val patchHotUpdate: Boolean = true,
    val sourceUri: String? = null,
    val expectedSha256: String? = null,
    val replaceExisting: Boolean = false,
) {

    /** Java 友好构建器。 */
    class Builder(private val pluginId: String, private val updatePolicy: UpdatePolicy) {
        private var wasmSource: Path? = null
        private var wasmBytes: ByteArray? = null
        private var version: String? = null
        private var business: String? = null
        private var patchHotUpdate: Boolean = true
        private var sourceUri: String? = null
        private var expectedSha256: String? = null
        private var replaceExisting: Boolean = false

        fun wasmSource(path: Path?) = apply { this.wasmSource = path }

        fun wasmBytes(bytes: ByteArray?) = apply { this.wasmBytes = bytes }

        fun version(version: String?) = apply { this.version = version }

        fun business(business: String?) = apply { this.business = business }

        fun patchHotUpdate(flag: Boolean) = apply { this.patchHotUpdate = flag }

        fun sourceUri(uri: String?) = apply { this.sourceUri = uri }

        fun expectedSha256(sha256: String?) = apply { this.expectedSha256 = sha256 }

        fun replaceExisting(flag: Boolean) = apply { this.replaceExisting = flag }

        fun build(): DeclarationRequest = DeclarationRequest(
            pluginId = pluginId,
            updatePolicy = updatePolicy,
            wasmSource = wasmSource,
            wasmBytes = wasmBytes,
            version = version,
            business = business,
            patchHotUpdate = patchHotUpdate,
            sourceUri = sourceUri,
            expectedSha256 = expectedSha256,
            replaceExisting = replaceExisting,
        )
    }

    companion object {
        @JvmStatic
        fun builder(pluginId: String, updatePolicy: UpdatePolicy): Builder =
            Builder(pluginId, updatePolicy)
    }
}

// --------------------------------------------------
// 更新请求（手动声明更新）
// --------------------------------------------------

/**
 * 手动声明更新请求。
 *
 * 适用场景：
 * - ONE_TIME_IMPORT 插件的非补丁版本更新（MINOR / MAJOR）；
 * - MANUAL 插件的一切更新；
 * - 任何需要人工确认的显式更新。
 */
class UpdateRequest(
    val pluginId: String,
    val wasmSource: Path? = null,
    val wasmBytes: ByteArray? = null,
    val toVersion: String? = null,
    val business: String? = null,
    val sourceUri: String? = null,
    val expectedSha256: String? = null,
) {

    /** Java 友好构建器。 */
    class Builder(private val pluginId: String) {
        private var wasmSource: Path? = null
        private var wasmBytes: ByteArray? = null
        private var toVersion: String? = null
        private var business: String? = null
        private var sourceUri: String? = null
        private var expectedSha256: String? = null

        fun wasmSource(path: Path?) = apply { this.wasmSource = path }

        fun wasmBytes(bytes: ByteArray?) = apply { this.wasmBytes = bytes }

        fun toVersion(version: String?) = apply { this.toVersion = version }

        fun business(business: String?) = apply { this.business = business }

        fun sourceUri(uri: String?) = apply { this.sourceUri = uri }

        fun expectedSha256(sha256: String?) = apply { this.expectedSha256 = sha256 }

        fun build(): UpdateRequest = UpdateRequest(
            pluginId = pluginId,
            wasmSource = wasmSource,
            wasmBytes = wasmBytes,
            toVersion = toVersion,
            business = business,
            sourceUri = sourceUri,
            expectedSha256 = expectedSha256,
        )
    }

    companion object {
        @JvmStatic
        fun builder(pluginId: String): Builder = Builder(pluginId)
    }
}

// --------------------------------------------------
// 更新订阅源（自动热更新的数据来源）
// --------------------------------------------------

/**
 * 更新订阅源：自动热更新循环从这里获取「远端有哪些新版本」。
 *
 * 生产实现通常是 gRPC（见 protos/hot_update.proto 的 HotUpdateService）；
 * 调试/离线场景可用 JSON 文件或 JSON HTTP（JsonUpdateFeed）。
 */
interface UpdateFeed {

    /** 返回当前可用的更新列表。实现方保证线程安全。 */
    fun availableUpdates(): List<AvailableUpdate>
}

/** 一条可用更新。 */
class AvailableUpdate(
    val pluginId: String,
    val version: String,
    val wasmSource: Path? = null,
    val wasmBytes: ByteArray? = null,
    val sourceUri: String? = null,
    val sha256: String? = null,
    /** 显式标记为修复补丁；为 null 时按 SemVer 版本变化推断。 */
    val isPatch: Boolean? = null,
) {

    override fun toString(): String =
        "AvailableUpdate(pluginId=$pluginId, version=$version, isPatch=$isPatch, sourceUri=$sourceUri)"

    /** Java 友好构建器。 */
    class Builder(private val pluginId: String, private val version: String) {
        private var wasmSource: Path? = null
        private var wasmBytes: ByteArray? = null
        private var sourceUri: String? = null
        private var sha256: String? = null
        private var isPatch: Boolean? = null

        fun wasmSource(path: Path?) = apply { this.wasmSource = path }

        fun wasmBytes(bytes: ByteArray?) = apply { this.wasmBytes = bytes }

        fun sourceUri(uri: String?) = apply { this.sourceUri = uri }

        fun sha256(sha256: String?) = apply { this.sha256 = sha256 }

        fun isPatch(flag: Boolean?) = apply { this.isPatch = flag }

        fun build(): AvailableUpdate = AvailableUpdate(
            pluginId = pluginId,
            version = version,
            wasmSource = wasmSource,
            wasmBytes = wasmBytes,
            sourceUri = sourceUri,
            sha256 = sha256,
            isPatch = isPatch,
        )
    }

    companion object {
        @JvmStatic
        fun builder(pluginId: String, version: String): Builder = Builder(pluginId, version)
    }
}

// --------------------------------------------------
// 结果类型
// --------------------------------------------------

/** 单条更新的处理结果状态。 */
enum class UpdateResultStatus { APPLIED, SKIPPED, FAILED }

/** 单条更新的处理结果。 */
data class UpdateOutcome(
    val pluginId: String,
    val version: String,
    val status: UpdateResultStatus,
    val changeKind: ChangeKind?,
    val detail: String? = null,
) {
    override fun toString(): String =
        "UpdateOutcome($pluginId -> $version $status${detail?.let { ": $it" } ?: ""})"
}

/** 一次 sync 的汇总报告。 */
data class SyncReport(
    val applied: List<UpdateOutcome>,
    val skipped: List<UpdateOutcome>,
    val failed: List<UpdateOutcome>,
) {
    val total: Int get() = applied.size + skipped.size + failed.size

    override fun toString(): String =
        "SyncReport(applied=${applied.size}, skipped=${skipped.size}, failed=${failed.size})"
}

/** 启动恢复报告。 */
data class BootReport(
    /** 成功恢复（加载进引擎）的插件数。 */
    val restoredCount: Int,
    /** 引擎中本来就在的插件。 */
    val alreadyLoaded: List<String>,
    /** 恢复失败的插件及原因。 */
    val restoreFailures: List<RestoreFailure>,
) {
    override fun toString(): String =
        "BootReport(restored=$restoredCount, already=${alreadyLoaded.size}, failures=${restoreFailures.size})"
}

/** 单个插件的恢复失败。 */
data class RestoreFailure(
    val pluginId: String,
    val version: String?,
    val error: String,
)

/** 对任意 Wasm 的体检报告（业务识别结果）。 */
data class InspectionReport(
    /** `BusinessDescription` 返回的业务标识（如 "Coupon"）。 */
    val business: String?,
    /** `version` 返回的插件自述版本。 */
    val version: String?,
    /** `health_check` 是否通过。 */
    val healthOk: Boolean,
    val sizeBytes: Long,
    val sha256: String,
)

/** 完整性核查问题。 */
data class IntegrityIssue(
    val pluginId: String,
    val kind: String,
    val detail: String,
) {
    companion object {
        const val FILE_MISSING = "FILE_MISSING"
        const val CHECKSUM_DRIFT = "CHECKSUM_DRIFT"
        const val ENGINE_MISSING = "ENGINE_MISSING"
        const val VERSION_MISMATCH = "VERSION_MISMATCH"
    }
}
