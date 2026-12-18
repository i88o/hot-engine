package com.hotengine.client.version

/**
 * 更新变化类型。
 *
 * - [PATCH]：修复补丁（即使是一次性导入的插件，也允许自动热更修复补丁）；
 * - [MINOR]：功能版本；
 * - [MAJOR]：大版本。
 */
enum class ChangeKind {
    PATCH,
    MINOR,
    MAJOR,
}

/** 版本号解析失败。 */
class VersionParseException(message: String) : RuntimeException(message)

/**
 * 语义化版本号（SemVer 2.0.0 子集）。
 *
 * 仅接受 `主.次.修订` 加可选 `-预发布后缀`，例如 `1.2.3`、`2.0.0-rc.1`。
 * 拒绝 `v` 前缀、前导零和部分数字，避免将 `1.0` 或 `01.0.0` 误当成版本号。
 */
data class SemVer(
    val major: Int,
    val minor: Int,
    val patch: Int,
    val preRelease: String? = null,
) : Comparable<SemVer> {

    override fun compareTo(other: SemVer): Int {
        var cmp = major.compareTo(other.major)
        if (cmp != 0) return cmp
        cmp = minor.compareTo(other.minor)
        if (cmp != 0) return cmp
        cmp = patch.compareTo(other.patch)
        if (cmp != 0) return cmp
        return comparePreRelease(preRelease, other.preRelease)
    }

    /** 正式版本高于同名预发布版本（1.0.0-rc.1 < 1.0.0）。 */
    private fun comparePreRelease(a: String?, b: String?): Int {
        if (a == b) return 0
        if (a == null) return 1
        if (b == null) return -1
        val aParts = a.split('.')
        val bParts = b.split('.')
        val minLen = minOf(aParts.size, bParts.size)
        for (i in 0 until minLen) {
            val cmp = compareIdentifier(aParts[i], bParts[i])
            if (cmp != 0) return cmp
        }
        return aParts.size.compareTo(bParts.size)
    }

    private fun compareIdentifier(a: String, b: String): Int {
        val aNum = a.toLongOrNull()
        val bNum = b.toLongOrNull()
        return when {
            aNum != null && bNum != null -> aNum.compareTo(bNum)
            aNum != null -> -1 // 数字标识符优先级低于字母数字标识符
            bNum != null -> 1
            else -> a.compareTo(b)
        }
    }

    /**
     * 计算从 [previous] 到当前版本的变化类型。
     *
     * @throws IllegalArgumentException 当前版本不比 previous 更新。
     */
    fun changeKindFrom(previous: SemVer): ChangeKind = when {
        major > previous.major -> ChangeKind.MAJOR
        major == previous.major && minor > previous.minor -> ChangeKind.MINOR
        major == previous.major && minor == previous.minor && patch > previous.patch -> ChangeKind.PATCH
        else -> throw IllegalArgumentException(
            "target version $this is not newer than current version $previous"
        )
    }

    override fun toString(): String =
        if (preRelease == null) "$major.$minor.$patch" else "$major.$minor.$patch-$preRelease"

    companion object {
        // SemVer 2.0.0：`+构建元数据` 合法但不参与比较与相等性（解析后丢弃）。
        private val PATTERN = Regex(
            "^(0|[1-9]\\d*)\\.(0|[1-9]\\d*)\\.(0|[1-9]\\d*)(?:-([0-9A-Za-z-]+(?:\\.[0-9A-Za-z-]+)*))?(?:\\+[0-9A-Za-z-]+(?:\\.[0-9A-Za-z-]+)*)?$"
        )

        /** 解析版本号，失败抛出 [VersionParseException]。 */
        fun parse(raw: String): SemVer {
            val trimmed = raw.trim()
            val match = PATTERN.matchEntire(trimmed)
                ?: throw VersionParseException(
                    "invalid version '$raw', expected semver like '1.2.3' or '1.2.3-rc.1'"
                )
            val (major, minor, patch, pre) = match.destructured
            return SemVer(major.toInt(), minor.toInt(), patch.toInt(), pre.ifEmpty { null })
        }

        /** 解析版本号，失败返回 null。 */
        @JvmStatic
        fun parseOrNull(raw: String?): SemVer? {
            if (raw.isNullOrBlank()) return null
            return try {
                parse(raw)
            } catch (_: VersionParseException) {
                null
            }
        }
    }
}
