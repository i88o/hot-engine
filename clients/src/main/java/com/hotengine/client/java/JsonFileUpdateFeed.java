package com.hotengine.client.java;

import com.hotengine.client.errors.ErrorCode;
import com.hotengine.client.errors.FeedException;
import com.hotengine.client.json.Json;
import com.hotengine.client.json.JsonValue;
import com.hotengine.client.version.SemVer;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Base64;
import java.util.List;

/**
 * 普通 JSON 文件订阅源（Java 侧 / **临时调试用**）。
 *
 * <p>对应需求「普通 json 用来临时调试」：测试或本地演示时，用一个 JSON 文件
 * 描述可用更新，无需部署 gRPC 服务。格式与 Kotlin 版一致：</p>
 *
 * <pre>{@code
 * { "updates": [
 *   { "pluginId": "coupon", "version": "1.0.1",
 *     "wasmSource": "wasm/coupon-1.0.1.wasm",
 *     "wasmBytesBase64": "AGV...", "sha256": "…", "isPatch": true } ] }
 * }</pre>
 */
public final class JsonFileUpdateFeed implements JavaUpdateFeed {

    private final Path file;

    public JsonFileUpdateFeed(Path file) {
        this.file = file;
    }

    @Override
    public List<JavaUpdateFeed.JavaAvailableUpdate> fetchUpdates() {
        if (!Files.exists(file)) {
            throw new FeedException("feed file not found: " + file);
        }
        JsonValue root;
        try {
            root = Json.parse(Files.readString(file));
        } catch (Exception e) {
            throw new FeedException("feed parse failed: " + e.getMessage(), e);
        }

        JsonValue.Arr items;
        if (root instanceof JsonValue.Arr) {
            items = (JsonValue.Arr) root;
        } else if (root instanceof JsonValue.Obj) {
            JsonValue updates = ((JsonValue.Obj) root).get("updates");
            if (!(updates instanceof JsonValue.Arr)) {
                throw new FeedException("missing 'updates' array: " + file);
            }
            items = (JsonValue.Arr) updates;
        } else {
            throw new FeedException("feed root must be an object: " + file);
        }

        List<JavaUpdateFeed.JavaAvailableUpdate> out = new ArrayList<>();
        int index = 0;
        for (JsonValue item : items) {
            out.add(parseItem(index++, item));
        }
        return out;
    }

    /** 解析单条更新描述。 */
    private static JavaUpdateFeed.JavaAvailableUpdate parseItem(int index, JsonValue item) {
        if (!(item instanceof JsonValue.Obj)) {
            throw new FeedException("feed item #" + index + " must be an object");
        }
        JsonValue.Obj entry = (JsonValue.Obj) item;
        String pluginId = str(entry, "pluginId");
        String version = str(entry, "version");
        if (pluginId == null || version == null) {
            throw new FeedException("feed item #" + index + " missing pluginId/version");
        }
        if (SemVer.parseOrNull(version) == null) {
            throw new FeedException("feed item #" + index + " invalid version: " + version);
        }

        String base64 = str(entry, "wasmBytesBase64");
        byte[] wasmBytes = null;
        if (base64 != null) {
            try {
                wasmBytes = Base64.getDecoder().decode(base64);
            } catch (IllegalArgumentException e) {
                throw new FeedException("feed item #" + index + " invalid base64", e);
            }
        }
        String wasmSource = str(entry, "wasmSource");

        JsonValue.Bool isPatch = entry.get("isPatch") instanceof JsonValue.Bool
                ? (JsonValue.Bool) entry.get("isPatch") : null;

        JavaUpdateFeed.JavaAvailableUpdate.Builder builder =
                JavaUpdateFeed.JavaAvailableUpdate.builder(pluginId, version)
                        .sourceUri(str(entry, "sourceUri"))
                        .sha256(str(entry, "sha256"))
                        .isPatch(isPatch == null ? null : Boolean.valueOf(isPatch.getValue()));
        if (wasmSource != null) {
            builder.wasmSource(Path.of(wasmSource));
        }
        if (wasmBytes != null) {
            builder.wasmBytes(wasmBytes);
        }
        return builder.build();
    }

    /** 读取字符串字段。 */
    private static String str(JsonValue.Obj entry, String key) {
        JsonValue value = entry.get(key);
        return value instanceof JsonValue.Str ? ((JsonValue.Str) value).getValue() : null;
    }
}
