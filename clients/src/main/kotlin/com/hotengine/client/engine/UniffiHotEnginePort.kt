package com.hotengine.client.engine

import com.hotengine.client.errors.EngineOperationException
import com.hotengine.client.errors.ErrorCode

/**
 * UniFFI 引擎端口（三端统一的首选通道）。
 *
 * 包装 UniFFI 生成的绑定类 `uniffi.hot_engine_uniffi.HotEngine`：
 * - Kotlin 直接使用；
 * - Java 消费同一份 JVM 绑定类（UniFFI 生成的 Kotlin 是标准 JVM 字节码）；
 * - Python 使用 UniFFI 生成的 Python 模块（独立适配器见 `clients/python`）。
 *
 * C ABI（[CabiHotEnginePort]）是独立兜底：当 UniFFI 原生库不可用时启用，
 * 见 [EnginePortProvider]。
 */
class UniffiHotEnginePort
@JvmOverloads
constructor(
    private val engine: com.hotengine.uniffi.hot_engine_uniffi.HotEngine =
        com.hotengine.uniffi.hot_engine_uniffi.HotEngine(),
) : HotEnginePort {

    override fun loadPlugin(pluginId: String, wasmPath: String) {
        try {
            engine.loadPlugin(pluginId, wasmPath)
        } catch (e: com.hotengine.uniffi.hot_engine_uniffi.FfiError) {
            throw mapLoad(pluginId, e)
        }
    }

    override fun reloadPlugin(
        pluginId: String,
        wasmPath: String,
        healthCheckFunction: String,
        healthCheckInput: ByteArray,
    ) {
        try {
            engine.reloadPlugin(pluginId, wasmPath, healthCheckFunction, healthCheckInput)
        } catch (e: com.hotengine.uniffi.hot_engine_uniffi.FfiError) {
            if (e is com.hotengine.uniffi.hot_engine_uniffi.FfiError.HealthCheck) {
                throw EngineOperationException(
                    "engine health check failed for '$pluginId': ${e.message}",
                    ErrorCode.ENGINE_HEALTH_CHECK_FAILED,
                    e,
                )
            }
            throw EngineOperationException(
                "engine reload '$pluginId' failed: ${e.message}",
                if (e is com.hotengine.uniffi.hot_engine_uniffi.FfiError.NotFound) {
                    ErrorCode.PLUGIN_NOT_FOUND
                } else {
                    ErrorCode.ENGINE_LOAD_FAILED
                },
                e,
            )
        }
    }

    override fun call(pluginId: String, function: String, input: ByteArray): ByteArray =
        try {
            engine.call(pluginId, function, input)
        } catch (e: com.hotengine.uniffi.hot_engine_uniffi.FfiError) {
            throw EngineOperationException(
                "engine call '$pluginId.$function' failed: ${e.message}",
                if (e is com.hotengine.uniffi.hot_engine_uniffi.FfiError.NotFound) {
                    ErrorCode.PLUGIN_NOT_FOUND
                } else {
                    ErrorCode.ENGINE_CALL_FAILED
                },
                e,
            )
        }

    override fun unloadPlugin(pluginId: String) {
        try {
            engine.unloadPlugin(pluginId)
        } catch (e: com.hotengine.uniffi.hot_engine_uniffi.FfiError) {
            throw EngineOperationException(
                "engine unload '$pluginId' failed: ${e.message}",
                if (e is com.hotengine.uniffi.hot_engine_uniffi.FfiError.NotFound) {
                    ErrorCode.PLUGIN_NOT_FOUND
                } else {
                    ErrorCode.ENGINE_UNLOAD_FAILED
                },
                e,
            )
        }
    }

    override fun contains(pluginId: String): Boolean = engine.contains(pluginId)

    override fun pluginCount(): Int = engine.pluginCount()

    override fun close() {
        // UniFFI 绑定对象由 GC 管理，无需显式释放。
    }

    private fun mapLoad(pluginId: String, e: com.hotengine.uniffi.hot_engine_uniffi.FfiError): EngineOperationException {
        val code = when (e) {
            is com.hotengine.uniffi.hot_engine_uniffi.FfiError.AlreadyExists -> ErrorCode.PLUGIN_EXISTS
            is com.hotengine.uniffi.hot_engine_uniffi.FfiError.InvalidInput -> ErrorCode.INVALID_INPUT
            is com.hotengine.uniffi.hot_engine_uniffi.FfiError.HealthCheck -> ErrorCode.ENGINE_HEALTH_CHECK_FAILED
            else -> ErrorCode.ENGINE_LOAD_FAILED
        }
        return EngineOperationException(
            "engine load '$pluginId' failed: ${e.message}", code, e
        )
    }

    companion object {
        /** 创建端口；原生库不可用时抛出异常，由调用方决定兜底。 */
        @JvmStatic
        fun create(): UniffiHotEnginePort = UniffiHotEnginePort()
    }
}

/**
 * 引擎端口工厂：**UniFFI 优先，C ABI 单独兜底**。
 *
 * ```kotlin
 * // 生产推荐：先试 UniFFI（Kotlin/Java/Python 三端统一），
 * // 加载失败（库缺失 / 平台不匹配）时自动降级到 C ABI。
 * val port = EnginePortProvider.createPreferred(jnaLibraryPath = "target/release")
 * ```
 */
object EnginePortProvider {

    /** 端口选择策略。 */
    enum class Preference {
        /** UniFFI 优先，失败自动降级 C ABI（默认）。 */
        UNIFFI_FIRST,

        /** 强制 C ABI（兜底调试 / 极简部署）。 */
        CABI_ONLY,
    }

    /**
     * 创建可用的引擎端口。
     *
     * @param jnaLibraryPath 原生库搜索路径（如 `target/release`）
     * @param preference 通道优先级
     * @return 可用的 [HotEnginePort] 与实际使用的通道名
     */
    @JvmOverloads
    fun createPreferred(
        jnaLibraryPath: String? = null,
        preference: Preference = Preference.UNIFFI_FIRST,
    ): Pair<HotEnginePort, String> {
        if (jnaLibraryPath != null) {
            val previous = System.getProperty("jna.library.path")
            System.setProperty(
                "jna.library.path",
                if (previous.isNullOrBlank()) jnaLibraryPath else "$previous:$jnaLibraryPath",
            )
        }

        if (preference == Preference.UNIFFI_FIRST) {
            try {
                val port = UniffiHotEnginePort.create()
                // 触发一次真实调用，确认原生库已正确加载。
                port.pluginCount()
                return port to "uniffi"
            } catch (t: Throwable) {
                // UniFFI 不可用 → C ABI 兜底。
            }
        }

        val port = CabiHotEnginePort(jnaLibraryPath = jnaLibraryPath)
        return port to "cabi"
    }
}
