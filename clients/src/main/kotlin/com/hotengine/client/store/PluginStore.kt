package com.hotengine.client.store

import com.hotengine.client.errors.InvalidInputException
import com.hotengine.client.errors.PathTraversalException
import com.hotengine.client.errors.StoreException
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.UUID

/** SHA-256 工具。 */
class Checksum private constructor(val value: String) {

    override fun toString(): String = value

    companion object {
        fun sha256(bytes: ByteArray): Checksum {
            val digest = MessageDigest.getInstance("SHA-256")
            val hash = digest.digest(bytes)
            return Checksum(hash.joinToString("") { "%02x".format(it) })
        }

        fun ofFile(path: Path): Checksum = sha256(Files.readAllBytes(path))

        /** 校验用户提供的 sha256 字符串格式（大小写不敏感）。 */
        fun normalize(value: String?): String? {
            if (value == null) return null
            val trimmed = value.trim().lowercase()
            if (trimmed.isEmpty()) return null
            if (!trimmed.matches(Regex("^[0-9a-f]{64}$"))) {
                throw InvalidInputException(
                    "invalid sha256 '$value': expected 64 hex characters"
                )
            }
            return trimmed
        }
    }
}

/**
 * 插件仓库：管理 Wasm 文件的暂存、校验、原子安装与清理。
 *
 * 目录布局：
 * ```
 * storeRoot/
 *   plugins/<pluginId>/<version>/plugin.wasm
 *   staging/stage-<uuid>.wasm
 * ```
 *
 * 安全设计：
 * - 插件 ID / 版本号经过白名单校验，杜绝路径穿越；
 * - 安装通过「暂存 → 校验 → 原子移动」完成，失败不会污染正式目录；
 * - 单文件大小上限可配置，防止误导入超大文件。
 */
class PluginStore(
    val root: Path,
    private val maxWasmBytes: Long = DEFAULT_MAX_WASM_BYTES,
) {

    data class StagedArtifact(val path: Path, val sha256: String, val sizeBytes: Long)

    data class InstalledArtifact(
        val pluginId: String,
        val version: String,
        val path: Path,
        val sha256: String,
    )

    init {
        require(maxWasmBytes > 0) { "maxWasmBytes must be positive" }
        try {
            Files.createDirectories(pluginsDir())
            Files.createDirectories(stagingDir())
        } catch (e: IOException) {
            throw StoreException("failed to initialize plugin store at $root", e)
        }
    }

    private fun pluginsDir(): Path = root.resolve("plugins")

    private fun stagingDir(): Path = root.resolve("staging")

    // --------------------------------------------------
    // 校验
    // --------------------------------------------------

    private fun validateId(pluginId: String) {
        if (pluginId.isBlank() || !ID_PATTERN.matches(pluginId)) {
            throw InvalidInputException(
                "invalid plugin id '$pluginId': allowed characters are [A-Za-z0-9._-], " +
                    "must start with a letter or digit, max length 64"
            )
        }
        // 双保险：即使正则误放行，也拦下目录分隔符与穿越序列。
        if (pluginId.contains('/') || pluginId.contains('\\') || pluginId.contains("..")) {
            throw PathTraversalException(
                "plugin id '$pluginId' contains path separator or traversal sequence"
            )
        }
    }

    private fun validateVersion(version: String) {
        if (version.isBlank() || !VERSION_PATTERN.matches(version)) {
            throw InvalidInputException(
                "invalid version '$version': expected semver like '1.2.3' or '1.2.3-rc.1'"
            )
        }
        if (version.contains('/') || version.contains('\\') || version.contains("..")) {
            throw PathTraversalException(
                "version '$version' contains path separator or traversal sequence"
            )
        }
    }

    // --------------------------------------------------
    // 暂存与安装
    // --------------------------------------------------

    /** 将本地文件暂存到仓库，并计算 SHA-256。 */
    fun stage(source: Path, expectedSha256: String? = null): StagedArtifact {
        if (!Files.isRegularFile(source)) {
            throw InvalidInputException("wasm source is not a regular file: $source")
        }
        return stage(Files.readAllBytes(source), expectedSha256)
    }

    /** 将字节内容暂存到仓库，并计算 SHA-256。 */
    fun stage(bytes: ByteArray, expectedSha256: String? = null): StagedArtifact {
        if (bytes.isEmpty()) {
            throw InvalidInputException("wasm content must not be empty")
        }
        if (bytes.size > maxWasmBytes) {
            throw InvalidInputException(
                "wasm size ${bytes.size} exceeds limit $maxWasmBytes bytes"
            )
        }
        val actual = Checksum.sha256(bytes).value
        val expected = Checksum.normalize(expectedSha256)
        if (expected != null && expected != actual) {
            throw com.hotengine.client.errors.ChecksumMismatchException(
                "wasm checksum mismatch: expected $expected but was $actual",
                expected = expected,
                actual = actual,
            )
        }

        val stagedPath = stagingDir().resolve("stage-${UUID.randomUUID()}.wasm")
        try {
            Files.write(stagedPath, bytes)
        } catch (e: IOException) {
            throw StoreException("failed to write staged wasm", e)
        }
        return StagedArtifact(stagedPath, actual, bytes.size.toLong())
    }

    /**
     * 将暂存文件原子安装为 `<id>/<version>/plugin.wasm`。
     *
     * 安装成功后暂存文件被移动（不复存在）。
     */
    fun install(pluginId: String, version: String, staged: StagedArtifact): InstalledArtifact {
        validateId(pluginId)
        validateVersion(version)
        if (!Files.isRegularFile(staged.path)) {
            throw StoreException("staged artifact is missing: ${staged.path}")
        }

        val targetDir = pluginsDir().resolve(pluginId).resolve(version)
        val target = targetDir.resolve(PLUGIN_FILE_NAME)

        try {
            Files.createDirectories(targetDir)
        } catch (e: IOException) {
            throw StoreException("failed to create target directory $targetDir", e)
        }

        try {
            try {
                Files.move(staged.path, target, StandardCopyOption.ATOMIC_MOVE)
            } catch (_: java.nio.file.AtomicMoveNotSupportedException) {
                Files.move(staged.path, target, StandardCopyOption.REPLACE_EXISTING)
            }
        } catch (e: IOException) {
            throw StoreException("failed to install artifact into $target", e)
        }

        return InstalledArtifact(pluginId, version, target, staged.sha256)
    }

    /** 正式工件路径（不保证存在）。 */
    fun artifactPath(pluginId: String, version: String): Path {
        validateId(pluginId)
        validateVersion(version)
        return pluginsDir().resolve(pluginId).resolve(version).resolve(PLUGIN_FILE_NAME)
    }

    /** 重新计算已安装工件的 SHA-256，用于完整性核查。工件不存在时返回 null。 */
    fun installedSha256(pluginId: String, version: String): String? {
        val path = artifactPath(pluginId, version)
        if (!Files.isRegularFile(path)) return null
        return Checksum.ofFile(path).value
    }

    /** 列出插件已安装的所有版本（按目录名返回）。 */
    fun installedVersions(pluginId: String): List<String> {
        val pluginDir = pluginsDir().resolve(pluginId)
        if (!Files.isDirectory(pluginDir)) return emptyList()
        return Files.list(pluginDir).use { stream ->
            stream
                .filter { Files.isDirectory(it) }
                .map { it.fileName.toString() }
                .sorted()
                .collect(java.util.stream.Collectors.toList())
        }
    }

    /** 删除指定版本的工件。 */
    fun deleteArtifact(pluginId: String, version: String) {
        validateId(pluginId)
        validateVersion(version)
        val versionDir = pluginsDir().resolve(pluginId).resolve(version)
        if (!Files.exists(versionDir)) return
        try {
            deleteRecursively(versionDir)
        } catch (e: IOException) {
            throw StoreException("failed to delete artifact $versionDir", e)
        }
    }

    /** 删除插件的所有版本工件（卸载时使用）。 */
    fun deleteAllVersions(pluginId: String) {
        validateId(pluginId)
        val pluginDir = pluginsDir().resolve(pluginId)
        if (!Files.exists(pluginDir)) return
        try {
            deleteRecursively(pluginDir)
        } catch (e: IOException) {
            throw StoreException("failed to delete plugin directory $pluginDir", e)
        }
    }

    /** 清理残留的暂存文件。 */
    fun purgeStaging() {
        val dir = stagingDir()
        if (!Files.isDirectory(dir)) return
        try {
            Files.list(dir).use { stream ->
                stream.filter { Files.isRegularFile(it) }.forEach { Files.deleteIfExists(it) }
            }
        } catch (e: IOException) {
            throw StoreException("failed to purge staging directory", e)
        }
    }

    private fun deleteRecursively(path: Path) {
        if (Files.isDirectory(path)) {
            Files.list(path).use { stream ->
                stream.forEach { deleteRecursively(it) }
            }
        }
        Files.deleteIfExists(path)
    }

    companion object {
        const val DEFAULT_MAX_WASM_BYTES: Long = 64L * 1024 * 1024
        const val PLUGIN_FILE_NAME: String = "plugin.wasm"

        private val ID_PATTERN = Regex("^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")
        private val VERSION_PATTERN = Regex(
            "^(0|[1-9]\\d*)\\.(0|[1-9]\\d*)\\.(0|[1-9]\\d*)(?:-[0-9A-Za-z-]+(?:\\.[0-9A-Za-z-]+)*)?$"
        )
    }
}
