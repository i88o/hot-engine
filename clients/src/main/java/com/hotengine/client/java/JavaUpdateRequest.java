package com.hotengine.client.java;

import java.nio.file.Path;

/**
 * 手动声明更新请求（Java 构建器风格）。
 *
 * 适用场景：
 * <ul>
 *   <li>ONE_TIME_IMPORT 插件的非补丁版本更新（MINOR / MAJOR）；</li>
 *   <li>MANUAL 插件的一切更新；</li>
 *   <li>任何需要人工确认的显式更新。</li>
 * </ul>
 */
public final class JavaUpdateRequest {

    private final com.hotengine.client.core.UpdateRequest delegate;

    private JavaUpdateRequest(com.hotengine.client.core.UpdateRequest delegate) {
        this.delegate = delegate;
    }

    /** 转换为 Kotlin 核心请求（包内可见）。 */
    com.hotengine.client.core.UpdateRequest toKotlin() {
        return delegate;
    }

    /** 入口：按插件 ID 创建构建器。 */
    public static Builder builder(String pluginId) {
        return new Builder(pluginId);
    }

    /** 流式构建器。 */
    public static final class Builder {

        private final com.hotengine.client.core.UpdateRequest.Builder inner;

        private Builder(String pluginId) {
            this.inner = com.hotengine.client.core.UpdateRequest.builder(pluginId);
        }

        /** 新版本 Wasm 路径（与字节版二选一）。 */
        public Builder wasmSource(Path path) {
            inner.wasmSource(path);
            return this;
        }

        /** 新版本 Wasm 字节（与路径版二选一）。 */
        public Builder wasmBytes(byte[] bytes) {
            inner.wasmBytes(bytes);
            return this;
        }

        /** 目标版本；为空且插件自述版本可解析时采用自述版本。 */
        public Builder toVersion(String version) {
            inner.toVersion(version);
            return this;
        }

        /** 期望业务标识（可选校验）。 */
        public Builder business(String business) {
            inner.business(business);
            return this;
        }

        /** 来源 URI（审计字段，可选）。 */
        public Builder sourceUri(String uri) {
            inner.sourceUri(uri);
            return this;
        }

        /** 期望 SHA-256（可选强校验）。 */
        public Builder expectedSha256(String sha256) {
            inner.expectedSha256(sha256);
            return this;
        }

        public JavaUpdateRequest build() {
            return new JavaUpdateRequest(inner.build());
        }
    }
}
