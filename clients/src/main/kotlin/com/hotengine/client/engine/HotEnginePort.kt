package com.hotengine.client.engine

import com.hotengine.client.errors.EngineOperationException
import com.hotengine.client.errors.ErrorCode

/**
 * 引擎端口：消费端与底层 WASM 引擎之间的唯一接口。
 *
 * 设计目的：
 * 1. 客户端核心逻辑（清单、策略、热更编排）不绑定具体引擎实现，
 *    可以在单测中使用 [FakeHotEnginePort]，在集成测试/生产中使用：
 *    - [CabiHotEnginePort]：通过 C ABI（JNA 直连 Rust 编译出的 cdylib）；
 *    - [UniffiHotEnginePort]：通过 UniFFI 生成的 Kotlin 绑定。
 *
 * 语义与 Rust 引擎严格对齐：
 * - [loadPlugin]：注册并加载插件，重复 ID 返回 AlreadyExists；
 * - [reloadPlugin]：热更新，引擎内部先对新 Wasm 执行健康检查，失败自动保留旧版本；
 * - [unloadPlugin]：卸载，在途请求可继续执行；
 * - [call]：调用插件导出函数（如 `version` / `BusinessDescription` / `health_check`）。
 */
interface HotEnginePort : AutoCloseable {

    /** 注册并加载插件。失败抛出 [EngineOperationException]。 */
    fun loadPlugin(pluginId: String, wasmPath: String)

    /**
     * 热更新插件。
     *
     * @param healthCheckFunction 健康检查函数名（约定为 `health_check`）
     * @param healthCheckInput 健康检查输入（约定传空）
     */
    fun reloadPlugin(
        pluginId: String,
        wasmPath: String,
        healthCheckFunction: String,
        healthCheckInput: ByteArray = ByteArray(0),
    )

    /** 调用插件函数，返回原始字节。 */
    fun call(pluginId: String, function: String, input: ByteArray = ByteArray(0)): ByteArray

    /** 卸载插件。 */
    fun unloadPlugin(pluginId: String)

    /** 插件是否已注册。 */
    fun contains(pluginId: String): Boolean

    /** 已注册插件数量。 */
    fun pluginCount(): Int

    override fun close() {
        // 默认无资源；具体实现按需覆写。
    }
}

/** 将引擎层的错误码归类为客户端错误码。 */
object EngineErrorMapping {

    fun loadFailed(pluginId: String, cause: Throwable): EngineOperationException =
        EngineOperationException(
            "engine failed to load plugin '$pluginId': ${cause.message}",
            ErrorCode.ENGINE_LOAD_FAILED,
            cause,
        )

    fun reloadFailed(pluginId: String, cause: Throwable): EngineOperationException =
        EngineOperationException(
            "engine failed to hot-update plugin '$pluginId': ${cause.message}",
            classifyReload(cause),
            cause,
        )

    private fun classifyReload(cause: Throwable): ErrorCode =
        when (cause.message?.lowercase()) {
            null -> ErrorCode.ENGINE_LOAD_FAILED
            else ->
                if (cause.message!!.contains("health check", ignoreCase = true)) {
                    ErrorCode.ENGINE_HEALTH_CHECK_FAILED
                } else {
                    ErrorCode.ENGINE_LOAD_FAILED
                }
        }

    fun callFailed(pluginId: String, function: String, cause: Throwable): EngineOperationException =
        EngineOperationException(
            "engine call '$pluginId.$function' failed: ${cause.message}",
            ErrorCode.ENGINE_CALL_FAILED,
            cause,
        )

    fun unloadFailed(pluginId: String, cause: Throwable): EngineOperationException =
        EngineOperationException(
            "engine failed to unload plugin '$pluginId': ${cause.message}",
            ErrorCode.ENGINE_UNLOAD_FAILED,
            cause,
        )
}
