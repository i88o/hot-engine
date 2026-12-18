package com.hotengine.client.engine

import com.hotengine.client.errors.EngineOperationException
import com.hotengine.client.errors.ErrorCode
import com.sun.jna.Library
import com.sun.jna.Native
import com.sun.jna.Pointer
import com.sun.jna.ptr.PointerByReference
import com.sun.jna.ptr.LongByReference
import java.util.concurrent.atomic.AtomicBoolean

/**
 * C ABI 绑定接口（与 `include/hot_engine.h` 声明一一对应）。
 *
 * 通过 JNA 直接加载 Rust 编译出的 `libhot_engine_cabi.so / .dylib / .dll`。
 * 这是 Kotlin / Java / Python 三端共用的底层引擎通道，无需为每门语言重复生成绑定。
 */
interface HotEngineCLibrary : Library {

    fun hot_engine_new(out: PointerByReference): Int

    fun hot_engine_free(engine: Pointer): Int

    fun hot_engine_load(engine: Pointer, pluginId: String, wasmPath: String): Int

    fun hot_engine_reload(
        engine: Pointer,
        pluginId: String,
        wasmPath: String,
        healthCheckFunction: String,
        healthCheckInput: ByteArray?,
        healthCheckInputLen: Long,
    ): Int

    fun hot_engine_call(
        engine: Pointer,
        pluginId: String,
        function: String,
        input: ByteArray?,
        inputLen: Long,
        outData: PointerByReference,
        outLen: LongByReference,
    ): Int

    fun hot_engine_free_buffer(data: Pointer?, len: Long): Int

    fun hot_engine_unload(engine: Pointer, pluginId: String): Int

    fun hot_engine_contains(engine: Pointer, pluginId: String): Int

    fun hot_engine_count(engine: Pointer): Int

    /** 读取最近一次错误信息，返回实际写入的字节数（0 表示无错误）。 */
    fun hot_engine_last_error(engine: Pointer, buf: ByteArray, bufLen: Int): Int

    companion object {
        const val OK: Int = 0
        const val ERR_NULL_ARG: Int = -1
        const val ERR_INVALID_INPUT: Int = -2
        const val ERR_ALREADY_EXISTS: Int = -3
        const val ERR_NOT_FOUND: Int = -4
        const val ERR_HEALTH_CHECK: Int = -5
        const val ERR_RUNTIME: Int = -6
        const val ERR_INTERNAL: Int = -7
    }
}

/**
 * 基于 C ABI 的引擎端口（JNA）。
 *
 * @param libraryName 动态库名（不含 `lib` 前缀），默认 `hot_engine_cabi`
 * @param jnaLibraryPath 额外的库搜索路径，会合并进 `jna.library.path`
 *
 * 用法：
 * ```kotlin
 * val port = CabiHotEnginePort(jnaLibraryPath = "target/release")
 * port.loadPlugin("coupon", "/path/to/coupon-1.0.0.wasm")
 * ```
 */
class CabiHotEnginePort(
    libraryName: String = "hot_engine_cabi",
    jnaLibraryPath: String? = null,
) : HotEnginePort {

    private val lib: HotEngineCLibrary
    private val handle: Pointer
    private val closed = AtomicBoolean(false)

    init {
        val previous = System.getProperty("jna.library.path")
        if (!jnaLibraryPath.isNullOrBlank()) {
            val merged = if (previous.isNullOrBlank()) jnaLibraryPath else "$previous:$jnaLibraryPath"
            System.setProperty("jna.library.path", merged)
        }
        lib = try {
            Native.load(libraryName, HotEngineCLibrary::class.java)
        } catch (e: UnsatisfiedLinkError) {
            throw EngineOperationException(
                "cannot load native library '$libraryName' (jna.library.path=${
                    System.getProperty("jna.library.path")
                }): ${e.message}",
                ErrorCode.ENGINE_LOAD_FAILED,
                e,
            )
        }

        val out = PointerByReference()
        val code = lib.hot_engine_new(out)
        if (code != HotEngineCLibrary.OK) {
            throw EngineOperationException(
                "engine initialization failed with code $code",
                mapCode(code),
            )
        }
        handle = out.value
            ?: throw EngineOperationException(
                "engine initialization returned null handle",
                ErrorCode.ENGINE_LOAD_FAILED,
            )
    }

    override fun loadPlugin(pluginId: String, wasmPath: String) {
        val code = lib.hot_engine_load(handle, pluginId, wasmPath)
        if (code != HotEngineCLibrary.OK) {
            throw EngineOperationException(
                "engine load '$pluginId' failed: ${lastError()} (code $code)",
                mapCode(code),
            )
        }
    }

    override fun reloadPlugin(
        pluginId: String,
        wasmPath: String,
        healthCheckFunction: String,
        healthCheckInput: ByteArray,
    ) {
        // 允许空输入：C ABI 约定 NULL + 0 表示无健康检查输入。
        val code = lib.hot_engine_reload(
            handle,
            pluginId,
            wasmPath,
            healthCheckFunction,
            if (healthCheckInput.isEmpty()) null else healthCheckInput,
            healthCheckInput.size.toLong(),
        )
        if (code != HotEngineCLibrary.OK) {
            val message = lastError()
            throw EngineOperationException(
                "engine reload '$pluginId' failed: $message (code $code)",
                if (code == HotEngineCLibrary.ERR_HEALTH_CHECK) {
                    ErrorCode.ENGINE_HEALTH_CHECK_FAILED
                } else {
                    mapCode(code)
                },
            )
        }
    }

    override fun call(pluginId: String, function: String, input: ByteArray): ByteArray {
        val outData = PointerByReference()
        val outLen = LongByReference()
        val code = lib.hot_engine_call(
            handle,
            pluginId,
            function,
            if (input.isEmpty()) null else input,
            input.size.toLong(),
            outData,
            outLen,
        )
        if (code != HotEngineCLibrary.OK) {
            throw EngineOperationException(
                "engine call '$pluginId.$function' failed: ${lastError()} (code $code)",
                mapCode(code),
            )
        }
        val dataPtr = outData.value
            ?: throw EngineOperationException(
                "engine call '$pluginId.$function' returned null buffer",
                ErrorCode.ENGINE_CALL_FAILED,
            )
        val length = outLen.value
        return try {
            if (length <= 0) ByteArray(0) else dataPtr.getByteArray(0, length.toInt())
        } finally {
            lib.hot_engine_free_buffer(dataPtr, length)
        }
    }

    override fun unloadPlugin(pluginId: String) {
        val code = lib.hot_engine_unload(handle, pluginId)
        if (code != HotEngineCLibrary.OK) {
            throw EngineOperationException(
                "engine unload '$pluginId' failed: ${lastError()} (code $code)",
                mapCode(code),
            )
        }
    }

    override fun contains(pluginId: String): Boolean =
        lib.hot_engine_contains(handle, pluginId) == 1

    override fun pluginCount(): Int {
        val count = lib.hot_engine_count(handle)
        require(count >= 0) { "engine count failed with code $count: ${lastError()}" }
        return count
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) {
            lib.hot_engine_free(handle)
        }
    }

    /** 读取引擎侧最近一次错误信息。 */
    private fun lastError(): String {
        val buf = ByteArray(1024)
        val written = try {
            lib.hot_engine_last_error(handle, buf, buf.size)
        } catch (_: Throwable) {
            return "(error message unavailable)"
        }
        if (written <= 0) return "(no error message)"
        return String(buf, 0, written, Charsets.UTF_8)
    }

    private fun mapCode(code: Int): ErrorCode = when (code) {
        HotEngineCLibrary.ERR_ALREADY_EXISTS -> ErrorCode.PLUGIN_EXISTS
        HotEngineCLibrary.ERR_NOT_FOUND -> ErrorCode.PLUGIN_NOT_FOUND
        HotEngineCLibrary.ERR_INVALID_INPUT -> ErrorCode.INVALID_INPUT
        HotEngineCLibrary.ERR_HEALTH_CHECK -> ErrorCode.ENGINE_HEALTH_CHECK_FAILED
        HotEngineCLibrary.ERR_NULL_ARG -> ErrorCode.INVALID_INPUT
        else -> ErrorCode.ENGINE_LOAD_FAILED
    }
}
