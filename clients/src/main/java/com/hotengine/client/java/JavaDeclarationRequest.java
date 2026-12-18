package com.hotengine.client.java;

import java.nio.file.Path;

/**
 * 首次声明插件请求（Java 构建器风格）。
 *
 * 「没注册过的插件必须手动声明」——Java 侧准入的唯一入口：
 * {@code HotUpdateClientJava.declare(JavaDeclarationRequest)}。
 *
 * 示例：
 * <pre>{@code
 * JavaDeclarationRequest req = JavaDeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
 *         .wasmSource(Path.of("coupon-1.0.0.wasm"))
 *         .business("Coupon")
 *         .build();
 * client.declare(req);
 * }</pre>
 */
public final class JavaDeclarationRequest {

    private final com.hotengine.client.core.DeclarationRequest delegate;

    private JavaDeclarationRequest(com.hotengine.client.core.DeclarationRequest delegate) {
        this.delegate = delegate;
    }

    com.hotengine.client.core.DeclarationRequest toKotlin() {
        return delegate;
    }

    public static Builder builder(String pluginId, com.hotengine.client.policy.UpdatePolicy policy) {
        return new Builder(pluginId, policy);
    }

    /** 流式构建器。 */
    public static final class Builder {

        private final com.hotengine.client.core.DeclarationRequest.Builder inner;

        private Builder(String pluginId, com.hotengine.client.policy.UpdatePolicy policy) {
            this.inner = com.hotengine.client.core.DeclarationRequest.builder(pluginId, policy);
        }

        /** Wasm 文件路径（与 wasmBytes 二选一）。 */
        public Builder wasmSource(Path path) {
            inner.wasmSource(path);
            return this;
        }

        /** Wasm 字节内容（与 wasmSource 二选一）。 */
        public Builder wasmBytes(byte[] bytes) {
            inner.wasmBytes(bytes);
            return this;
        }

        /** 目标版本号；为空时询问插件 version 函数。 */
        public Builder version(String version) {
            inner.version(version);
            return this;
        }

        /** 期望业务标识；严格模式下与插件 BusinessDescription 比对。 */
        public Builder business(String business) {
            inner.business(business);
            return this;
        }

        /** 一次性导入策略下是否允许自动热更修复补丁（默认 true）。 */
        public Builder patchHotUpdate(boolean flag) {
            inner.patchHotUpdate(flag);
            return this;
        }

        /** 来源 URI（审计字段）。 */
        public Builder sourceUri(String uri) {
            inner.sourceUri(uri);
            return this;
        }

        /** 期望 SHA-256（提供则强校验）。 */
        public Builder expectedSha256(String sha256) {
            inner.expectedSha256(sha256);
            return this;
        }

        /** 是否允许替换已存在的插件（默认拒绝）。 */
        public Builder replaceExisting(boolean flag) {
            inner.replaceExisting(flag);
            return this;
        }

        public JavaDeclarationRequest build() {
            return new JavaDeclarationRequest(inner.build());
        }
    }
}

