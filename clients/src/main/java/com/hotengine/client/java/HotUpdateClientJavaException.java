package com.hotengine.client.java;

/**
 * Java 门面统一异常。
 *
 * 由 Kotlin 的 {@code HotUpdateClientException} 转换而来：
 * {@link #getCode()} 返回错误码名（如 NOT_DECLARED / CHECKSUM_MISMATCH），
 * {@link #getCause()} 保留原始异常。
 */
public class HotUpdateClientJavaException extends RuntimeException {

    private final String code;

    HotUpdateClientJavaException(com.hotengine.client.errors.HotUpdateClientException cause) {
        super(cause.getMessage(), cause);
        this.code = cause.getCode().name();
    }

    /** 错误码名：ErrorCode 枚举名。 */
    public String getCode() { return code; }

    /** 是否为「未声明」类错误（未注册插件需要手动声明）。 */
    public boolean isNotDeclared() {
        return "NOT_DECLARED".equals(code);
    }

    @Override
    public String toString() {
        return "HotUpdateClientJavaException[" + code + "]: " + getMessage();
    }
}
