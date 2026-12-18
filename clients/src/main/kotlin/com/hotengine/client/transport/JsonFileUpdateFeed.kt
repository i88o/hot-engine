package com.hotengine.client.transport

import com.hotengine.client.core.AvailableUpdate
import com.hotengine.client.core.UpdateFeed
import com.hotengine.client.errors.ErrorCode
import com.hotengine.client.errors.FeedException
import com.hotengine.client.json.Json
import com.hotengine.client.json.JsonValue
import com.hotengine.client.version.SemVer
import java.nio.file.Files
import java.nio.file.Path
import java.util.Base64

/**
 * 普通 JSON 文件订阅源（Kotlin / **临时调试用**）。
 *
 * 对应需求「普通 json 用来临时调试」：测试或本地演示时，
 * 用一个 JSON 文件描述可用更新，无需部署 gRPC 服务。
 *
 * 支持两种顶层结构：数组或 `{"updates": [...]}`。条目字段：
 *
 * ```json
 * {
 *   "pluginId": "coupon",
 *   "version": "1.0.1",
 *   "wasmSource": "wasm/coupon-1.0.1.wasm",
 *   "wasmBytesBase64": "AGV...",
 *   "sourceUri": "file:///wasm/coupon-1.0.1.wasm",
 *   "sha256": "…",
 *   "isPatch": true
 * }
 * ```
 */
class JsonFileUpdateFeed(private val file: Path) : UpdateFeed {

    override fun availableUpdates(): List<AvailableUpdate> {
        if (!Files.exists(file)) {
            throw FeedException("feed file not found: $file")
        }
        val text = Files.readString(file)
        val root = Json.parse(text)
        val items: JsonValue.Arr = when (root) {
            is JsonValue.Arr -> root
            is JsonValue.Obj -> root["updates"] as? JsonValue.Arr
                ?: throw FeedException("missing 'updates' array: $file")
            else -> throw FeedException("feed root must be an object: $file")
        }

        return items.items.mapIndexed { index, item ->
            val entry = item as? JsonValue.Obj
                ?: throw FeedException("feed item #$index must be an object")

            fun str(key: String): String? {
                val v = entry[key]
                return if (v is JsonValue.Str) v.value else null
            }

            val pluginId = str("pluginId")
                ?: throw FeedException("feed item #$index missing pluginId")
            val version = str("version")
                ?: throw FeedException("feed item #$index missing version")
            if (SemVer.parseOrNull(version) == null) {
                throw FeedException("feed item #$index invalid version: $version")
            }

            val wasmBytes = str("wasmBytesBase64")?.let {
                try {
                    Base64.getDecoder().decode(it)
                } catch (e: IllegalArgumentException) {
                    throw FeedException("feed item #$index invalid base64", cause = e)
                }
            }
            val wasmSource = str("wasmSource")?.let { Path.of(it) }

            AvailableUpdate(
                pluginId = pluginId,
                version = version,
                wasmSource = wasmSource,
                wasmBytes = wasmBytes,
                sourceUri = str("sourceUri"),
                sha256 = str("sha256"),
                isPatch = (entry["isPatch"] as? JsonValue.Bool)?.value,
            )
        }
    }
}
