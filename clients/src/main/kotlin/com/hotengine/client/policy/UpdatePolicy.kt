package com.hotengine.client.policy

import com.hotengine.client.version.ChangeKind

/**
 * 插件更新策略，写入清单 JSON 的 `updatePolicy` 字段。
 *
 * - [AUTO_HOT_UPDATE]：消费端注册过的插件，新版本（含补丁）检测到后自动热更新；
 * - [ONE_TIME_IMPORT]：一次性导入的插件，不参与自动更新；
 *   但修复补丁（PATCH）默认仍然自动热更（见 `patchHotUpdate`）；
 *   非 PATCH 版本变化必须重新走手动声明；
 * - [MANUAL]：任何更新（包括补丁）都必须显式手动声明后才执行。
 */
enum class UpdatePolicy(val wireName: String) {
    AUTO_HOT_UPDATE("AUTO_HOT_UPDATE"),
    ONE_TIME_IMPORT("ONE_TIME_IMPORT"),
    MANUAL("MANUAL");

    /**
     * 自动路径（feed 驱动的 sync / applyPatch）是否允许直接热更。
     *
     * @param changeKind 本次版本变化类型
     * @param patchHotUpdate 该插件是否允许自动应用修复补丁
     */
    fun allowsAutoApply(changeKind: ChangeKind, patchHotUpdate: Boolean): PolicyDecision =
        when (this) {
            AUTO_HOT_UPDATE -> PolicyDecision.allowed()

            ONE_TIME_IMPORT ->
                if (changeKind == ChangeKind.PATCH && patchHotUpdate) {
                    PolicyDecision.allowed()
                } else {
                    PolicyDecision.denied(
                        "plugin uses ONE_TIME_IMPORT policy: fix patches may auto hot-update, " +
                            "but this update requires a manual declaration first"
                    )
                }

            MANUAL -> PolicyDecision.denied(
                "plugin uses MANUAL policy: every update (including fix patches) " +
                    "requires an explicit manual declaration"
            )
        }

    companion object {
        fun fromWireName(name: String): UpdatePolicy? =
            entries.firstOrNull { it.wireName == name }
    }
}

/** 策略判定结果。 */
data class PolicyDecision(val allowed: Boolean, val reason: String? = null) {
    companion object {
        fun allowed(): PolicyDecision = PolicyDecision(true)

        fun denied(reason: String): PolicyDecision = PolicyDecision(false, reason)
    }
}
