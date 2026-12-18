package com.hotengine.client.fake

import com.hotengine.client.engine.HotEnginePort
import java.util.Collections
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/**
 * 内存版引擎端口（单元测试用）。
 *
 * 完整实现 [HotEnginePort] 的语义并支持故障注入：
 * - `failNextReloadWith`：下一次 reload 抛异常（模拟坏包/健康检查失败）；
 * - `failNextLoadWith`：下一次 load 抛异常；
 * - `versions`：记录每次 load/reload 的 (pluginId -> wasmPath)。
 */
class FakeEnginePort : HotEnginePort {

    /** 插件当前工件路径（load/reload 记录）。 */
    val versions: MutableMap<String, String> = ConcurrentHashMap()

    /** 已加载插件集合。 */
    val loaded: MutableSet<String> = Collections.newSetFromMap(ConcurrentHashMap())

    val loadCount = AtomicInteger()
    val reloadCount = AtomicInteger()
    val unloadCount = AtomicInteger()
    val callCount = AtomicInteger()

    @Volatile
    var failNextLoadWith: Throwable? = null

    @Volatile
    var failNextReloadWith: Throwable? = null

    /** call() 的模拟返回：固定业务描述。 */
    @Volatile
    /** BusinessDescription 导出函数返回值（业务识别）。 */
    var businessDescription: String = "Coupon"

    /** version 导出函数返回值。 */
    var selfVersion: String = "1"

    var callResults: MutableMap<String, ByteArray> = ConcurrentHashMap()

    override fun loadPlugin(pluginId: String, wasmPath: String) {
        failNextLoadWith?.let { err ->
            failNextLoadWith = null
            throw err
        }
        loadCount.incrementAndGet()
        versions[pluginId] = wasmPath
        loaded.add(pluginId)
    }

    override fun reloadPlugin(
        pluginId: String,
        wasmPath: String,
        healthCheckFunction: String,
        healthCheckInput: ByteArray,
    ) {
        failNextReloadWith?.let { err ->
            failNextReloadWith = null
            throw err
        }
        reloadCount.incrementAndGet()
        versions[pluginId] = wasmPath
        loaded.add(pluginId)
    }

    override fun call(pluginId: String, function: String, input: ByteArray): ByteArray {
        callCount.incrementAndGet()
        if (pluginId !in loaded) {
            throw com.hotengine.client.errors.EngineOperationException(
                "not loaded: $pluginId",
                com.hotengine.client.errors.ErrorCode.PLUGIN_NOT_FOUND,
            )
        }
        return when (function) {
            "BusinessDescription" -> businessDescription.toByteArray()
            "version" -> selfVersion.toByteArray()
            "health_check" -> "ok".toByteArray()
            else -> callResults["$pluginId.$function"] ?: function.toByteArray()
        }
    }

    override fun unloadPlugin(pluginId: String) {
        unloadCount.incrementAndGet()
        loaded.remove(pluginId)
        versions.remove(pluginId)
    }

    override fun contains(pluginId: String): Boolean = pluginId in loaded

    override fun pluginCount(): Int = loaded.size

    /** 重置全部状态（测试隔离）。 */
    fun reset() {
        versions.clear()
        loaded.clear()
        failNextLoadWith = null
        failNextReloadWith = null
        callResults.clear()
        loadCount.set(0)
        reloadCount.set(0)
        unloadCount.set(0)
        callCount.set(0)
    }
}
