// GENERATED FILE - hand-maintained UniFFI (v0.33) Kotlin/JNA bindings for hot-engine.
//
// 对应 Rust crate: hot-engine-uniffi (namespace `hot_engine_uniffi`)
// 绑定方式：JNA direct mapping（非 Panama），运行时依赖 net.java.dev.jna:jna。
//
// 生成一致性由三层校验保证：
//   1. contract version == 33
//   2. 7 个 API checksum（方法签名哈希，and 0xFFFF mask 后比对）
//   3. 错误枚举 6 变体（全部携带 String 字段，与 Rust error.rs 一一对应）
//
// 符号命名（uniffi 0.33 实测约定）：
//   methods      = uniffi_{crate}_fn_method_{object}_{name}
//   constructors = uniffi_{crate}_fn_constructor_{object}_{name}
//   rustbuffer   = ffi_{crate}_rustbuffer_{alloc,free,reserve,from_bytes}
//   checksums    = uniffi_{crate}_checksum_{method|constructor}_...

@file:Suppress("NAME_SHADOWING", "UNUSED_PARAMETER", "UNUSED_VARIABLE", "RedundantExplicitType", "USELESS_CAST", "UNUSED_EXPRESSION", "VARIABLE_USELESS_NON_NULL_DECLARATION", "MAYBE_UNINITIALIZED_VAR", "RemoveExplicitSuperCalls", "RemoveRedundantCallsOfConversionMethods", "RemoveEmptyPrimaryConstructor", "RemoveEmptyClassBody", "UNNECESSARY_NOT_NULL_ASSERTION", "AssignmentsAreNotExpressions", "UNUSED_ANONYMOUS_PARAMETER", "DEPRECATION", "UNCHECKED_CAST", "HasPlatformType", "CanBeParameter", "unused")

package com.hotengine.uniffi.hot_engine_uniffi

import com.sun.jna.Callback
import com.sun.jna.Library
import com.sun.jna.Memory
import com.sun.jna.Native
import com.sun.jna.Pointer
import com.sun.jna.Structure
import com.sun.jna.ptr.PointerByReference
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.atomic.AtomicLong
import kotlin.IllegalStateException
import kotlin.RuntimeException

// ---------------------------------------------------------------------------
// RustBuffer：Rust 侧 Vec<u8> 的 FFI 载体（ByValue 传递）。
// ---------------------------------------------------------------------------

public open class RustBuffer(
    /** 与 Rust RustBuffer{usize,usize,*mut u8} 对齐：capacity/len 是 8 字节。 */
    @JvmField public var capacity: Long,
    @JvmField public var len: Long,
    @JvmField public var data: Pointer?,
) : Structure() {
    /** JNA 反序列化所需的无参构造。 */
    public constructor() : this(0L, 0L, null)

    /** 按 JNA 约定标记字段顺序（必须返回 java.util.List 才能真正 override）。 */
    override fun getFieldOrder(): MutableList<String> = java.util.Arrays.asList("capacity", "len", "data")

    public class ByValue : RustBuffer, Structure.ByValue {
        public constructor(capacity: Long, len: Long, data: Pointer?) : super(capacity, len, data)

        public constructor() : super(0L, 0L, null)

        init {
            clear()
        }

        /** 释放 Rust 侧缓冲区（调用 ffi_..._rustbuffer_free）。 */
        public fun free(): Unit {
            uniffiRustCall { status ->
                UniffiLib.ffi_hot_engine_uniffi_rustbuffer_free(this, status)
            }
        }
    }

    /**
     * 将缓冲区暴露为只读 ByteBuffer（大端序，与 Rust 序列化约定一致）。
     * 注意：仅在 free() 之前有效。
     */
    public fun asByteBuffer(): ByteBuffer? {
        if (data == null) {
            return null
        }
        val blob = data!!.getByteBuffer(0, len.toLong())
        return blob.order(ByteOrder.BIG_ENDIAN)
    }
}

public object RustBufferInternal {
    /** 分配一个新的 Rust 侧缓冲区。 */
    public fun alloc(size: Int): RustBuffer.ByValue =
        uniffiRustCall { status ->
            UniffiLib.ffi_hot_engine_uniffi_rustbuffer_alloc(size, status)
        }

    /** 从 Kotlin 字节数组构造 Rust 缓冲区。 */
    public fun fromBytes(bytes: ByteArray): RustBuffer.ByValue {
        val mem = Memory((bytes.size + 1).toLong())
        mem.write(0, bytes, 0, bytes.size)
        mem.setByte(bytes.size.toLong(), 0) // NUL 哨兵，便于 native 侧调试
        val value = RustBuffer.ByValue(0L, 0L, mem)
        return uniffiRustCall { status ->
            UniffiLib.ffi_hot_engine_uniffi_rustbuffer_from_bytes(value, status)
        }
    }
}

// ---------------------------------------------------------------------------
// FfiConverter：Kotlin 类型 <-> FFI 类型的转换接口。
// ---------------------------------------------------------------------------

public interface FfiConverter<KotlinType, FfiType> {
    public fun lift(value: FfiType): KotlinType
    public fun lower(value: KotlinType): FfiType
    public fun read(buf: ByteBuffer): KotlinType
    public fun allocationSize(value: KotlinType): ULong
    public fun write(value: KotlinType, buf: ByteBuffer)
}

/** 通过 RustBuffer（堆缓冲）搬运的复杂类型基类。 */
public abstract class FfiConverterRustBuffer<KotlinType> : FfiConverter<KotlinType, RustBuffer.ByValue> {
    public fun lowerIntoRustBuffer(value: KotlinType): RustBuffer.ByValue {
        // 预估容量不足时 Rust 侧会自动 reserve，这里给足余量。
        val rbuf = RustBufferInternal.alloc(allocationSize(value).toInt())
        try {
            val buf = rbuf.asByteBuffer() ?: throw RuntimeException("empty buffer")
            write(value, buf)
            val outBuf = rbuf.asByteBuffer() ?: throw RuntimeException("empty buffer")
            val out = RustBuffer.ByValue(rbuf.capacity, buf.position().toLong(), rbuf.data)
            out.write()
            return out
        } catch (e: Throwable) {
            rbuf.free()
            throw e
        }
    }

    public fun liftFromRustBuffer(rbuf: RustBuffer.ByValue): KotlinType {
        val buf = rbuf.asByteBuffer() ?: throw RuntimeException("empty buffer")
        val item = read(buf)
        if (buf.hasRemaining()) {
            throw RuntimeException("junk remaining in buffer after lifting")
        }
        return item
    }
}

// ---------------------------------------------------------------------------
// call status：Rust 调用状态（成功 / 错误 / panic）。
// ---------------------------------------------------------------------------

public class UniffiRustCallStatus : Structure() {
    @JvmField public var code: Byte = 0
    @JvmField public var error_buf: RustBuffer.ByValue = RustBuffer.ByValue()

    override fun getFieldOrder(): MutableList<String> = java.util.Arrays.asList("code", "error_buf")

    public companion object {
        public const val CALL_PANIC: Byte = 2
        public const val CALL_ERROR: Byte = 1
    }
}

/** 线程本地复用的 status 结构体（避免每次调用分配）。 */
public object UniffiRustCallStatusBuffer {
    private val threadLocalStatus = object : ThreadLocal<UniffiRustCallStatus>() {
        override fun initialValue(): UniffiRustCallStatus = UniffiRustCallStatus()
    }

    public fun get(): UniffiRustCallStatus = threadLocalStatus.get()

    /**
     * CALL_ERROR 时把错误缓冲区拷贝出来（status 结构体在线程间复用，
     * 必须取出后立刻 lift，避免被下一次调用覆盖）。
     */
    public fun takeFailure(): UniffiRustCallStatus {
        val status = threadLocalStatus.get()
        val out = UniffiRustCallStatus()
        out.code = status.code
        out.error_buf = status.error_buf
        status.error_buf = RustBuffer.ByValue()
        return out
    }
}

/**
 * 通用 Rust 调用封装：status.code != 0 时抛 InternalException。
 * 返回值由调用方从 statusConsumer 闭包中取得。
 */
public fun <T> uniffiRustCall(statusConsumer: (UniffiRustCallStatus) -> T): T {
    val status = UniffiRustCallStatusBuffer.get()
    status.code = 0
    val result = statusConsumer(status)
    when (status.code) {
        UniffiRustCallStatus.CALL_ERROR -> {
            val st = UniffiRustCallStatusBuffer.takeFailure()
            try {
                throw uniffiHandleCallError(st)
            } finally {
                st.error_buf.free()
            }
        }
        UniffiRustCallStatus.CALL_PANIC -> {
            val st = UniffiRustCallStatusBuffer.takeFailure()
            try {
                throw InternalException(uniffiConvertRustBufferToString(st.error_buf))
            } finally {
                st.error_buf.free()
            }
        }
    }
    return result
}

/** 带错误枚举提升的调用封装：CALL_ERROR 时 lift 成 FfiError 子类抛出。 */
public fun <T, E : kotlin.Exception> uniffiRustCallWithError(
    errorHandler: UniffiRustCallStatusErrorHandler<E>,
    statusConsumer: (UniffiRustCallStatus) -> T,
): T {
    val status = UniffiRustCallStatusBuffer.get()
    status.code = 0
    val result = statusConsumer(status)
    when (status.code) {
        UniffiRustCallStatus.CALL_ERROR -> {
            val st = UniffiRustCallStatusBuffer.takeFailure()
            try {
                throw errorHandler.lift(st.error_buf)
            } finally {
                st.error_buf.free()
            }
        }
        UniffiRustCallStatus.CALL_PANIC -> {
            val st = UniffiRustCallStatusBuffer.takeFailure()
            try {
                throw InternalException(uniffiConvertRustBufferToString(st.error_buf))
            } finally {
                st.error_buf.free()
            }
        }
    }
    return result
}

public interface UniffiRustCallStatusErrorHandler<E : kotlin.Exception> {
    public fun lift(error_buf: RustBuffer.ByValue): E
}

/** CALL_ERROR 但无错误转换器时的兜底。 */
public fun uniffiHandleCallError(status: UniffiRustCallStatus): RuntimeException {
    return InternalException(uniffiConvertRustBufferToString(status.error_buf))
}

public fun uniffiConvertRustBufferToString(buf: RustBuffer.ByValue): String {
    val bb = buf.asByteBuffer() ?: return ""
    val bytes = ByteArray(bb.remaining())
    bb.get(bytes)
    return String(bytes, Charsets.UTF_8)
}

public class InternalException(message: String) : RuntimeException(message)

// ---------------------------------------------------------------------------
// 基础类型转换器。
// ---------------------------------------------------------------------------

public object FfiConverterString : FfiConverterRustBuffer<String>() {
    // read/write 用于嵌套序列化（如 FfiError 变体字段）：i32 长度前缀 + 内容。
    override fun read(buf: ByteBuffer): String {
        val len = buf.int
        val bytes = ByteArray(len)
        buf.get(bytes)
        return String(bytes, Charsets.UTF_8)
    }

    override fun allocationSize(value: String): ULong {
        val utf8Bytes = value.toByteArray(Charsets.UTF_8)
        return (4UL + (utf8Bytes.size + 16).toULong())
    }

    override fun write(value: String, buf: ByteBuffer) {
        val utf8Bytes = value.toByteArray(Charsets.UTF_8)
        buf.putInt(utf8Bytes.size)
        buf.put(utf8Bytes)
    }

    // lift/lower 用于顶层参数/返回值：RustBuffer 内容即 UTF-8 字节，无前缀。
    override fun lift(value: RustBuffer.ByValue): String {
        val bb = value.asByteBuffer() ?: return ""
        val bytes = ByteArray(bb.remaining())
        bb.get(bytes)
        return String(bytes, Charsets.UTF_8)
    }

    override fun lower(value: String): RustBuffer.ByValue {
        val bytes = value.toByteArray(Charsets.UTF_8)
        val rbuf = RustBufferInternal.alloc(bytes.size)
        try {
            val buf = rbuf.asByteBuffer() ?: throw RuntimeException("empty buffer")
            buf.put(bytes)
            return RustBuffer.ByValue(rbuf.capacity, bytes.size.toLong(), rbuf.data)
        } catch (e: Throwable) {
            rbuf.free()
            throw e
        }
    }
}

public object FfiConverterByteArray : FfiConverterRustBuffer<ByteArray>() {
    // read/write 用于嵌套序列化：i32 长度前缀 + 内容。
    override fun read(buf: ByteBuffer): ByteArray {
        val len = buf.int
        val bytes = ByteArray(len)
        buf.get(bytes)
        return bytes
    }

    override fun allocationSize(value: ByteArray): ULong {
        return (4UL + value.size.toULong() + 16UL)
    }

    override fun write(value: ByteArray, buf: ByteBuffer) {
        buf.putInt(value.size)
        buf.put(value)
    }

    // lift/lower 用于顶层参数/返回值：Vec<u8> 走基类序列化（带 i32 前缀）。
    override fun lift(value: RustBuffer.ByValue): ByteArray = liftFromRustBuffer(value)
    override fun lower(value: ByteArray): RustBuffer.ByValue = lowerIntoRustBuffer(value)
}

public object FfiConverterBoolean : FfiConverter<Boolean, Byte> {
    override fun lift(value: Byte): Boolean = value.toInt() != 0
    override fun read(buf: ByteBuffer): Boolean = lift(buf.get())
    override fun lower(value: Boolean): Byte = if (value) 1.toByte() else 0.toByte()
    override fun allocationSize(value: Boolean) = 1UL
    override fun write(value: Boolean, buf: ByteBuffer) {
        buf.put(lower(value))
    }
}

/** Rust u32/int32 -> Kotlin Int（本接口中 plugin_count 返回 i32，量级安全）。 */
public object FfiConverterInt : FfiConverter<Int, Int> {
    override fun lift(value: Int): Int = value
    override fun read(buf: ByteBuffer): Int = buf.getInt()
    override fun lower(value: Int): Int = value
    override fun allocationSize(value: Int) = 4UL
    override fun write(value: Int, buf: ByteBuffer) {
        buf.putInt(value)
    }
}

// ---------------------------------------------------------------------------
// Cleaner：句柄释放辅助（JNA 内部 Cleaner，无需额外依赖）。
// ---------------------------------------------------------------------------

public object UniffiCleaner {
    public val CLEANER: com.sun.jna.internal.Cleaner by lazy { com.sun.jna.internal.Cleaner.getCleaner() }
}

// ---------------------------------------------------------------------------
// 对象句柄工具。
// ---------------------------------------------------------------------------

/** 单例型对象（无独立句柄语义）标记。 */
public object NoHandle

// ---------------------------------------------------------------------------
// FfiError：与 Rust error.rs 一一对应（全部 6 个变体都携带 String 字段）。
// 变体序号 = Rust enum 声明序（1..6），序列化 = i32 变体号 + String。
// ---------------------------------------------------------------------------

public sealed class FfiError : kotlin.Exception() {
    /** 变体 1：Runtime 初始化失败。 */
    public class RuntimeInitialization(public val v1: kotlin.String) : FfiError() {
        override val message: String
            get() = "failed to initialize runtime: ${v1}"
    }

    /** 变体 2：插件未注册或不存在。 */
    public class NotFound(public val v1: kotlin.String) : FfiError() {
        override val message: String
            get() = "plugin not found: ${v1}"
    }

    /** 变体 3：插件已注册，重复加载被拒绝。 */
    public class AlreadyExists(public val v1: kotlin.String) : FfiError() {
        override val message: String
            get() = "plugin already exists: ${v1}"
    }

    /** 变体 4：健康检查失败（热更候选被拒绝，旧版本继续服务）。 */
    public class HealthCheck(public val v1: kotlin.String) : FfiError() {
        override val message: String
            get() = "plugin health check failed: ${v1}"
    }

    /** 变体 5：调用方传入的参数不合法。 */
    public class InvalidInput(public val v1: kotlin.String) : FfiError() {
        override val message: String
            get() = "invalid input: ${v1}"
    }

    /** 变体 6：其他引擎操作失败。 */
    public class Engine(public val v1: kotlin.String) : FfiError() {
        override val message: String
            get() = "engine operation failed: ${v1}"
    }

    public companion object ErrorHandler : UniffiRustCallStatusErrorHandler<FfiError> {
        override fun lift(error_buf: RustBuffer.ByValue): FfiError = FfiConverterTypeFfiError.lift(error_buf)
    }
}

public object FfiConverterTypeFfiError : FfiConverterRustBuffer<FfiError>() {
    override fun read(buf: ByteBuffer): FfiError {
        return when (val variant = buf.getInt()) {
            1 -> FfiError.RuntimeInitialization(FfiConverterString.read(buf))
            2 -> FfiError.NotFound(FfiConverterString.read(buf))
            3 -> FfiError.AlreadyExists(FfiConverterString.read(buf))
            4 -> FfiError.HealthCheck(FfiConverterString.read(buf))
            5 -> FfiError.InvalidInput(FfiConverterString.read(buf))
            6 -> FfiError.Engine(FfiConverterString.read(buf))
            else -> throw RuntimeException("invalid error enum value $variant, something is very wrong!!")
        }
    }

    override fun allocationSize(value: FfiError): ULong {
        return when (value) {
            is FfiError.RuntimeInitialization -> (4UL + FfiConverterString.allocationSize(value.v1))
            is FfiError.NotFound -> (4UL + FfiConverterString.allocationSize(value.v1))
            is FfiError.AlreadyExists -> (4UL + FfiConverterString.allocationSize(value.v1))
            is FfiError.HealthCheck -> (4UL + FfiConverterString.allocationSize(value.v1))
            is FfiError.InvalidInput -> (4UL + FfiConverterString.allocationSize(value.v1))
            is FfiError.Engine -> (4UL + FfiConverterString.allocationSize(value.v1))
        }
    }

    override fun lift(value: RustBuffer.ByValue): FfiError = liftFromRustBuffer(value)

    override fun lower(value: FfiError): RustBuffer.ByValue = lowerIntoRustBuffer(value)

    override fun write(value: FfiError, buf: ByteBuffer) {
        when (value) {
            is FfiError.RuntimeInitialization -> {
                buf.putInt(1)
                FfiConverterString.write(value.v1, buf)
                Unit
            }
            is FfiError.NotFound -> {
                buf.putInt(2)
                FfiConverterString.write(value.v1, buf)
                Unit
            }
            is FfiError.AlreadyExists -> {
                buf.putInt(3)
                FfiConverterString.write(value.v1, buf)
                Unit
            }
            is FfiError.HealthCheck -> {
                buf.putInt(4)
                FfiConverterString.write(value.v1, buf)
                Unit
            }
            is FfiError.InvalidInput -> {
                buf.putInt(5)
                FfiConverterString.write(value.v1, buf)
                Unit
            }
            is FfiError.Engine -> {
                buf.putInt(6)
                FfiConverterString.write(value.v1, buf)
                Unit
            }
        }.let { /* makes the `when` an expression, ensuring exhaustiveness */ }
    }
}

// ---------------------------------------------------------------------------
// HotEngine：UniFFI 接口对象（Rust 侧 uniffi::Object）。
// 句柄是 u64，通过 clone/free 函数管理生命周期。
// ---------------------------------------------------------------------------

public interface HotEngineInterface {
    /** 调用插件函数（输入输出均为 protobuf 字节流，临时调试也可用 JSON）。 */
    public fun call(pluginId: String, function: String, input: ByteArray): ByteArray

    /** 加载并注册插件（重复 ID 抛 FfiError.AlreadyExists）。 */
    public fun loadPlugin(pluginId: String, wasmPath: String): Unit

    /**
     * 热更新插件：加载候选版本 -> 健康检查 -> 原子激活。
     * 候选健康检查失败时抛 FfiError.HealthCheck，旧版本继续服务。
     */
    public fun reloadPlugin(pluginId: String, wasmPath: String, healthCheckFunction: String, healthCheckInput: ByteArray): Unit

    /** 卸载插件（未注册时抛 FfiError.NotFound）。 */
    public fun unloadPlugin(pluginId: String): Unit

    /** 插件是否已注册。 */
    public fun contains(pluginId: String): Boolean

    /** 已注册插件数量。 */
    public fun pluginCount(): Int
}

public open class HotEngine internal constructor(
    withHandle: Any?,
    protected val handle: Long,
) : AutoCloseable, HotEngineInterface {
    /** 新建引擎（Rust 侧 HotEngine::new）。 */
    public constructor() : this(
        NoHandle,
        uniffiRustCallWithError(FfiError.ErrorHandler) { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_constructor_hotengine_new(status)
        },
    )

    public val uniffiHandle: Long
        get() = handle

    public val callCounter: AtomicLong = AtomicLong(0)

    /** @suppress UniFFI 内部实现，请勿直接调用。 */
    public fun callWithHandle(
        pluginId: String,
        function: String,
        input: ByteArray,
    ): ByteArray {
        callCounter.incrementAndGet()
        return uniffiRustCallWithError(FfiError.ErrorHandler) { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_method_hotengine_call(
                uniffiCloneHandle(),
                FfiConverterString.lower(pluginId),
                FfiConverterString.lower(function),
                FfiConverterByteArray.lower(input),
                status,
            )
        }.let { rbuf ->
            try {
                FfiConverterByteArray.lift(rbuf)
            } finally {
                rbuf.free()
            }
        }
    }

    public fun uniffiCloneHandle(): Long {
        return uniffiRustCall { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_clone_hotengine(handle, status)
        }
    }

    public fun uniffiDestroy(): Unit {
        uniffiRustCall { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_free_hotengine(handle, status)
        }
    }

    @Synchronized
    public override fun close(): Unit {
        if (handle != 0L) {
            uniffiDestroy()
        }
    }

    override fun call(pluginId: String, function: String, input: ByteArray): ByteArray {
        return callWithHandle(pluginId, function, input)
    }

    override fun loadPlugin(pluginId: String, wasmPath: String): Unit {
        callCounter.incrementAndGet()
        uniffiRustCallWithError(FfiError.ErrorHandler) { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_method_hotengine_load_plugin(
                uniffiCloneHandle(),
                FfiConverterString.lower(pluginId),
                FfiConverterString.lower(wasmPath),
                status,
            )
        }
    }

    override fun reloadPlugin(pluginId: String, wasmPath: String, healthCheckFunction: String, healthCheckInput: ByteArray): Unit {
        callCounter.incrementAndGet()
        uniffiRustCallWithError(FfiError.ErrorHandler) { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_method_hotengine_reload_plugin(
                uniffiCloneHandle(),
                FfiConverterString.lower(pluginId),
                FfiConverterString.lower(wasmPath),
                FfiConverterString.lower(healthCheckFunction),
                FfiConverterByteArray.lower(healthCheckInput),
                status,
            )
        }
    }

    override fun unloadPlugin(pluginId: String): Unit {
        callCounter.incrementAndGet()
        uniffiRustCallWithError(FfiError.ErrorHandler) { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_method_hotengine_unload_plugin(
                uniffiCloneHandle(),
                FfiConverterString.lower(pluginId),
                status,
            )
        }
    }

    override fun contains(pluginId: String): Boolean {
        callCounter.incrementAndGet()
        return uniffiRustCallWithError(FfiError.ErrorHandler) { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_method_hotengine_contains(
                uniffiCloneHandle(),
                FfiConverterString.lower(pluginId),
                status,
            )
        }.let { FfiConverterBoolean.lift(it) }
    }

    override fun pluginCount(): Int {
        callCounter.incrementAndGet()
        return uniffiRustCallWithError(FfiError.ErrorHandler) { status ->
            UniffiLib.uniffi_hot_engine_uniffi_fn_method_hotengine_plugin_count(
                uniffiCloneHandle(),
                status,
            )
        }.let { FfiConverterInt.lift(it) }
    }
}

public object FfiConverterTypeHotEngine : FfiConverter<HotEngine, Long> {
    override fun lift(value: Long): HotEngine {
        if (value == 0L) {
            throw InternalException("Raw handle value was null")
        }
        return HotEngine(NoHandle, value)
    }

    override fun read(buf: ByteBuffer): HotEngine {
        // 对象类型通过 RustBuffer 传输的场景（返回值非句柄直传时）
        throw InternalException("HotEngine is passed as a raw handle in this interface")
    }

    override fun lower(value: HotEngine): Long = value.uniffiCloneHandle()

    override fun allocationSize(value: HotEngine): ULong = 8UL

    override fun write(value: HotEngine, buf: ByteBuffer) {
        buf.putLong(lower(value))
    }
}

public interface Disposable {
    public fun destroy()
}

// ---------------------------------------------------------------------------
// UniffiLib：FFI 符号绑定（JNA direct mapping）。
// ---------------------------------------------------------------------------

/**
 * FFI 符号绑定。
 *
 * JNA direct mapping：object 内声明 external fun，init 块中
 * Native.register 把符号注册到包含 external fun 的类上。
 */
public object UniffiLib {
    init {
        Native.register(UniffiLib::class.java, findLibraryName())
    }

    /** 可用系统属性 uniffi.component.hot_engine_uniffi.libraryOverride 覆盖库名。 */
    private fun findLibraryName(): String {
        val override = System.getProperty("uniffi.component.hot_engine_uniffi.libraryOverride")
        if (override != null) {
            return override
        }
        return "hot_engine_uniffi"
    }

// --- rustbuffer 基础符号（无 uniffi 前缀） ---

    public external fun ffi_hot_engine_uniffi_rustbuffer_alloc(size: Int, status: UniffiRustCallStatus): RustBuffer.ByValue

    public external fun ffi_hot_engine_uniffi_rustbuffer_free(buf: RustBuffer.ByValue, status: UniffiRustCallStatus)

    public external fun ffi_hot_engine_uniffi_rustbuffer_from_bytes(bytes: RustBuffer.ByValue, status: UniffiRustCallStatus): RustBuffer.ByValue

    public external fun ffi_hot_engine_uniffi_rustbuffer_reserve(buf: RustBuffer.ByValue, additional: Int, status: UniffiRustCallStatus): RustBuffer.ByValue

    // --- contract version ---

    public external fun ffi_hot_engine_uniffi_uniffi_contract_version(): Int

    // --- checksum 符号 ---

    public external fun uniffi_hot_engine_uniffi_checksum_method_hotengine_call(): Short

    public external fun uniffi_hot_engine_uniffi_checksum_method_hotengine_load_plugin(): Short

    public external fun uniffi_hot_engine_uniffi_checksum_method_hotengine_reload_plugin(): Short

    public external fun uniffi_hot_engine_uniffi_checksum_method_hotengine_unload_plugin(): Short

    public external fun uniffi_hot_engine_uniffi_checksum_method_hotengine_contains(): Short

    public external fun uniffi_hot_engine_uniffi_checksum_method_hotengine_plugin_count(): Short

    public external fun uniffi_hot_engine_uniffi_checksum_constructor_hotengine_new(): Short

    // --- scaffolding 符号 ---

    public external fun uniffi_hot_engine_uniffi_fn_constructor_hotengine_new(status: UniffiRustCallStatus): Long

    public external fun uniffi_hot_engine_uniffi_fn_clone_hotengine(handle: Long, status: UniffiRustCallStatus): Long

    public external fun uniffi_hot_engine_uniffi_fn_free_hotengine(handle: Long, status: UniffiRustCallStatus)

    public external fun uniffi_hot_engine_uniffi_fn_method_hotengine_call(handle: Long, pluginId: RustBuffer.ByValue, function: RustBuffer.ByValue, input: RustBuffer.ByValue, status: UniffiRustCallStatus): RustBuffer.ByValue

    public external fun uniffi_hot_engine_uniffi_fn_method_hotengine_load_plugin(handle: Long, pluginId: RustBuffer.ByValue, wasmPath: RustBuffer.ByValue, status: UniffiRustCallStatus)

    public external fun uniffi_hot_engine_uniffi_fn_method_hotengine_reload_plugin(handle: Long, pluginId: RustBuffer.ByValue, wasmPath: RustBuffer.ByValue, healthCheckFunction: RustBuffer.ByValue, healthCheckInput: RustBuffer.ByValue, status: UniffiRustCallStatus)

    public external fun uniffi_hot_engine_uniffi_fn_method_hotengine_unload_plugin(handle: Long, pluginId: RustBuffer.ByValue, status: UniffiRustCallStatus)

    public external fun uniffi_hot_engine_uniffi_fn_method_hotengine_contains(handle: Long, pluginId: RustBuffer.ByValue, status: UniffiRustCallStatus): Byte

    public external fun uniffi_hot_engine_uniffi_fn_method_hotengine_plugin_count(handle: Long, status: UniffiRustCallStatus): Int
}

// ---------------------------------------------------------------------------
// 初始化校验。
// ---------------------------------------------------------------------------

/** 校验 contract version。 */
public fun uniffiCheckContractApiVersion() {
    val bindingsContractVersion = 33
    val scaffoldingContractVersion = UniffiLib.ffi_hot_engine_uniffi_uniffi_contract_version()
    if (bindingsContractVersion != scaffoldingContractVersion) {
        throw InternalException("UniFFI contract version mismatch: try cleaning and rebuilding your project")
    }
}

/** 校验 7 个 API checksum（and 0xFFFF 屏蔽符号位差异）。 */
public fun uniffiCheckApiChecksums() {
    if (UniffiLib.uniffi_hot_engine_uniffi_checksum_method_hotengine_call().toInt() and 0xFFFF != 734) {
        throw InternalException("UniFFI API checksum mismatch (method_hotengine_call): try cleaning and rebuilding your project")
    }
    if (UniffiLib.uniffi_hot_engine_uniffi_checksum_method_hotengine_load_plugin().toInt() and 0xFFFF != 20606) {
        throw InternalException("UniFFI API checksum mismatch (method_hotengine_load_plugin): try cleaning and rebuilding your project")
    }
    if (UniffiLib.uniffi_hot_engine_uniffi_checksum_method_hotengine_reload_plugin().toInt() and 0xFFFF != 55035) {
        throw InternalException("UniFFI API checksum mismatch (method_hotengine_reload_plugin): try cleaning and rebuilding your project")
    }
    if (UniffiLib.uniffi_hot_engine_uniffi_checksum_method_hotengine_unload_plugin().toInt() and 0xFFFF != 63306) {
        throw InternalException("UniFFI API checksum mismatch (method_hotengine_unload_plugin): try cleaning and rebuilding your project")
    }
    if (UniffiLib.uniffi_hot_engine_uniffi_checksum_method_hotengine_contains().toInt() and 0xFFFF != 62516) {
        throw InternalException("UniFFI API checksum mismatch (method_hotengine_contains): try cleaning and rebuilding your project")
    }
    if (UniffiLib.uniffi_hot_engine_uniffi_checksum_method_hotengine_plugin_count().toInt() and 0xFFFF != 52321) {
        throw InternalException("UniFFI API checksum mismatch (method_hotengine_plugin_count): try cleaning and rebuilding your project")
    }
    if (UniffiLib.uniffi_hot_engine_uniffi_checksum_constructor_hotengine_new().toInt() and 0xFFFF != 16726) {
        throw InternalException("UniFFI API checksum mismatch (constructor_hotengine_new): try cleaning and rebuilding your project")
    }
}

@Volatile
private var uniffiInitialized: Boolean = false

/** 幂等初始化：首次使用前调用（JNA 类在首次访问时自动注册 native 符号）。 */
public fun uniffiEnsureHotEngineUniffiInitialized() {
    if (uniffiInitialized) {
        return
    }
    synchronized(UniffiLib) {
        if (uniffiInitialized) {
            return
        }
        // 触发 UniffiLib 类加载与 Native.register。
        val v = UniffiLib.ffi_hot_engine_uniffi_uniffi_contract_version()
        uniffiCheckContractApiVersion()
        uniffiCheckApiChecksums()
        uniffiInitialized = true
    }
}
