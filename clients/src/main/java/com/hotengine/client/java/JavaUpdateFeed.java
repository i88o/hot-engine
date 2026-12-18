package com.hotengine.client.java;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * 更新订阅源（Java 侧）。
 *
 * 生产环境推荐实现 {@link GrpcUpdateFeed}（protos/hot_update.proto 的
 * HotUpdateService.CheckUpdates）；临时调试可用 {@link JsonFileUpdateFeed}。
 */
public interface JavaUpdateFeed {

    /** 返回当前可用的更新列表。 */
    List<JavaAvailableUpdate> fetchUpdates();

    /** 一条可用更新。 */
    final class JavaAvailableUpdate {

        private final com.hotengine.client.core.AvailableUpdate delegate;

        private JavaAvailableUpdate(com.hotengine.client.core.AvailableUpdate delegate) {
            this.delegate = delegate;
        }

        public static Builder builder(String pluginId, String version) {
            return new Builder(pluginId, version);
        }

        public String getPluginId() { return delegate.getPluginId(); }

        public String getVersion() { return delegate.getVersion(); }

        public Path getWasmSource() { return delegate.getWasmSource(); }

        public byte[] getWasmBytes() { return delegate.getWasmBytes(); }

        public String getSourceUri() { return delegate.getSourceUri(); }

        public String getSha256() { return delegate.getSha256(); }

        public Boolean getIsPatch() { return delegate.isPatch(); }

        com.hotengine.client.core.AvailableUpdate toKotlin() {
            return delegate;
        }

        @Override
        public String toString() {
            return delegate.toString();
        }

        /** 流式构建器。 */
        public static final class Builder {

            private final com.hotengine.client.core.AvailableUpdate.Builder inner;

            private Builder(String pluginId, String version) {
                this.inner = com.hotengine.client.core.AvailableUpdate.builder(pluginId, version);
            }

            public Builder wasmSource(Path path) {
                inner.wasmSource(path);
                return this;
            }

            public Builder wasmBytes(byte[] bytes) {
                inner.wasmBytes(bytes);
                return this;
            }

            public Builder sourceUri(String uri) {
                inner.sourceUri(uri);
                return this;
            }

            public Builder sha256(String sha256) {
                inner.sha256(sha256);
                return this;
            }

            /** 显式标记为修复补丁；null 表示按 SemVer 推断。 */
            public Builder isPatch(Boolean flag) {
                inner.isPatch(flag);
                return this;
            }

            public JavaAvailableUpdate build() {
                return new JavaAvailableUpdate(inner.build());
            }
        }
    }

    /** 将 Java 订阅源适配为 Kotlin 订阅源（包内可见）。 */
    static com.hotengine.client.core.UpdateFeed toKotlin(JavaUpdateFeed feed) {
        return () -> {
            List<com.hotengine.client.core.AvailableUpdate> out = new ArrayList<>();
            for (JavaAvailableUpdate u : feed.fetchUpdates()) {
                out.add(u.toKotlin());
            }
            return out;
        };
    }
}
