package com.hotengine.client.errors

/**
 * 消费端错误码。
 *
 * Java 侧通过 `exception.code().name()` 获取；Kotlin 侧直接模式匹配具体异常类型。
 */
enum class ErrorCode {
    /** 清单 JSON 解析失败。 */
    MANIFEST_PARSE,

    /** 清单结构不符合 schema。 */
    SCHEMA_VALIDATION,

    /** 清单读写失败。 */
    MANIFEST_IO,

    /** 主清单与备份均损坏，客户端进入隔离状态拒绝自动更新。 */
    QUARANTINED,

    /** 版本号不合法。 */
    VERSION_PARSE,

    /** SHA-256 校验失败。 */
    CHECKSUM_MISMATCH,

    /** 插件未声明：未注册插件的加载/更新必须先手动声明。 */
    NOT_DECLARED,

    /** 插件已存在，不允许重复声明。 */
    PLUGIN_EXISTS,

    /** 插件不存在。 */
    PLUGIN_NOT_FOUND,

    /** 引擎加载失败。 */
    ENGINE_LOAD_FAILED,

    /** 引擎健康检查失败（候选版本被拒绝，旧版本继续服务）。 */
    ENGINE_HEALTH_CHECK_FAILED,

    /** 引擎函数调用失败。 */
    ENGINE_CALL_FAILED,

    /** 引擎卸载失败。 */
    ENGINE_UNLOAD_FAILED,

    /** 业务标识不匹配（BusinessDescription 与声明不一致）。 */
    BUSINESS_MISMATCH,

    /** 插件 ID / 版本号试图进行路径穿越。 */
    PATH_TRAVERSAL,

    /** 插件仓库文件操作失败。 */
    STORE_IO,

    /** 状态冲突（如对非补丁版本调用 applyPatch）。 */
    CONFLICT,

    /** 其他入参不合法。 */
    INVALID_INPUT,

    /** 更新订阅源（gRPC / JSON feed）访问失败。 */
    FEED_ERROR,
}

/** 消费端统一异常基类。 */
open class HotUpdateClientException(
    message: String,
    val code: ErrorCode,
    cause: Throwable? = null,
) : RuntimeException(message, cause)

/** 更新订阅源（gRPC / JSON feed）访问失败。 */
class FeedException @JvmOverloads constructor(message: String, cause: Throwable? = null) :
    HotUpdateClientException(message, ErrorCode.FEED_ERROR, cause)

/** 清单 JSON 解析失败。 */
class ManifestParseException(message: String, cause: Throwable? = null) :
    HotUpdateClientException(message, ErrorCode.MANIFEST_PARSE, cause)

/** 清单结构不符合 schema。 */
class SchemaValidationException(message: String) :
    HotUpdateClientException(message, ErrorCode.SCHEMA_VALIDATION)

/** 清单读写失败。 */
class ManifestIoException(message: String, cause: Throwable? = null) :
    HotUpdateClientException(message, ErrorCode.MANIFEST_IO, cause)

/** 主清单与备份均损坏。客户端拒绝自动更新，需要人工介入。 */
class ManifestRecoveryException(message: String, cause: Throwable? = null) :
    HotUpdateClientException(message, ErrorCode.QUARANTINED, cause)

/** 版本号不合法。 */
class InvalidVersionException(message: String, cause: Throwable? = null) :
    HotUpdateClientException(message, ErrorCode.VERSION_PARSE, cause)

/** SHA-256 校验失败。 */
class ChecksumMismatchException(
    message: String,
    val expected: String,
    val actual: String,
) : HotUpdateClientException(message, ErrorCode.CHECKSUM_MISMATCH)

/** 插件未声明：未注册的插件必须先手动声明。 */
class NotDeclaredException(message: String) :
    HotUpdateClientException(message, ErrorCode.NOT_DECLARED)

/** 插件已存在。 */
class PluginExistsException(message: String) :
    HotUpdateClientException(message, ErrorCode.PLUGIN_EXISTS)

/** 插件不存在。 */
class PluginNotFoundException(message: String) :
    HotUpdateClientException(message, ErrorCode.PLUGIN_NOT_FOUND)

/** 引擎操作失败。 */
class EngineOperationException @JvmOverloads constructor(message: String, code: ErrorCode, cause: Throwable? = null) :
    HotUpdateClientException(message, code, cause)

/** 业务标识不匹配。 */
class BusinessMismatchException(
    message: String,
    val expected: String?,
    val actual: String?,
) : HotUpdateClientException(message, ErrorCode.BUSINESS_MISMATCH)

/** 路径穿越或非法标识符。 */
class PathTraversalException(message: String) :
    HotUpdateClientException(message, ErrorCode.PATH_TRAVERSAL)

/** 插件仓库文件操作失败。 */
class StoreException(message: String, cause: Throwable? = null) :
    HotUpdateClientException(message, ErrorCode.STORE_IO, cause)

/** 状态冲突。 */
class ConflictException(message: String) :
    HotUpdateClientException(message, ErrorCode.CONFLICT)

/** 入参不合法。 */
class InvalidInputException(message: String) :
    HotUpdateClientException(message, ErrorCode.INVALID_INPUT)
