package com.hotengine.client.manifest

import com.hotengine.client.errors.InvalidInputException
import com.hotengine.client.errors.SchemaValidationException
import com.hotengine.client.json.Json
import com.hotengine.client.json.JsonValue
import com.hotengine.client.policy.UpdatePolicy
import com.hotengine.client.store.Checksum

/** 清单默认配置：引擎约定的标准函数名。 */
data class ManifestDefaults(
    val healthCheckFunction: String = DEFAULT_HEALTH_CHECK,
    val versionFunction: String = DEFAULT_VERSION,
    val businessFunction: String = DEFAULT_BUSINESS,
) {
    companion object {
        const val DEFAULT_HEALTH_CHECK = "health_check"
        const val DEFAULT_VERSION = "version"
        const val DEFAULT_BUSINESS = "BusinessDescription"
    }
}

/** 清单历史事件（审计用）。 */
data class HistoryEvent(
    val at: String,
    val action: String,
    val fromVersion: String?,
    val toVersion: String?,
    val result: String,
    val detail: String? = null,
) {
    companion object {
        const val RESULT_SUCCESS = "success"
        const val RESULT_FAILURE = "failure"
    }
}

/**
 * 清单中的单个插件条目。
 *
 * [version] 是清单声明的目标版本；[installedVersion] 是引擎当前实际热更到的版本。
 * 正常情况下两者一致；更新失败回滚后 [installedVersion] 保持旧版本。
 */
data class PluginEntry(
    val id: String,
    val business: String?,
    val version: String,
    val updatePolicy: UpdatePolicy,
    val patchHotUpdate: Boolean,
    val sourceUri: String?,
    val sourceSha256: String?,
    val installedVersion: String?,
    val installedPath: String?,
    val installedSha256: String?,
    val declaredAt: String,
    val updatedAt: String,
    val history: List<HistoryEvent>,
)

/**
 * 客户端 Wasm 插件清单：一个 JSON 文件统一管理所有 Wasm 插件。
 *
 * 文件结构：
 * ```json
 * {
 *   "schemaVersion": 1,
 *   "updatedAt": "2026-12-09T10:00:00Z",
 *   "defaults": { "healthCheckFunction": "health_check", "versionFunction": "version", "businessFunction": "BusinessDescription" },
 *   "plugins": [
 *     {
 *       "id": "coupon",
 *       "business": "Coupon",
 *       "version": "1.0.0",
 *       "updatePolicy": "AUTO_HOT_UPDATE",
 *       "patchHotUpdate": true,
 *       "sourceUri": "https://cdn.example.com/coupon-1.0.0.wasm",
 *       "sourceSha256": "…",
 *       "installedVersion": "1.0.0",
 *       "installedPath": "plugins/coupon/1.0.0/plugin.wasm",
 *       "installedSha256": "…",
 *       "declaredAt": "…",
 *       "updatedAt": "…",
 *       "history": []
 *     }
 *   ]
 * }
 * ```
 */
data class PluginManifest(
    val schemaVersion: Int = SUPPORTED_SCHEMA_VERSION,
    val updatedAt: String? = null,
    val defaults: ManifestDefaults = ManifestDefaults(),
    val entries: Map<String, PluginEntry> = LinkedHashMap(),
) {

    fun toJsonValue(): JsonValue {
        val pluginsArray = JsonValue.array(
            entries.values.map { entry ->
                JsonValue.Obj(
                    linkedMapOf(
                        "id" to JsonValue.of(entry.id),
                        "business" to (entry.business?.let { JsonValue.of(it) } ?: JsonValue.Null),
                        "version" to JsonValue.of(entry.version),
                        "updatePolicy" to JsonValue.of(entry.updatePolicy.wireName),
                        "patchHotUpdate" to JsonValue.of(entry.patchHotUpdate),
                        "sourceUri" to (entry.sourceUri?.let { JsonValue.of(it) } ?: JsonValue.Null),
                        "sourceSha256" to (entry.sourceSha256?.let { JsonValue.of(it) } ?: JsonValue.Null),
                        "installedVersion" to (entry.installedVersion?.let { JsonValue.of(it) } ?: JsonValue.Null),
                        "installedPath" to (entry.installedPath?.let { JsonValue.of(it) } ?: JsonValue.Null),
                        "installedSha256" to (entry.installedSha256?.let { JsonValue.of(it) } ?: JsonValue.Null),
                        "declaredAt" to JsonValue.of(entry.declaredAt),
                        "updatedAt" to JsonValue.of(entry.updatedAt),
                        "history" to JsonValue.array(
                            entry.history.map { event ->
                                JsonValue.Obj(
                                    linkedMapOf(
                                        "at" to JsonValue.of(event.at),
                                        "action" to JsonValue.of(event.action),
                                        "fromVersion" to (event.fromVersion?.let { JsonValue.of(it) } ?: JsonValue.Null),
                                        "toVersion" to (event.toVersion?.let { JsonValue.of(it) } ?: JsonValue.Null),
                                        "result" to JsonValue.of(event.result),
                                        "detail" to (event.detail?.let { JsonValue.of(it) } ?: JsonValue.Null),
                                    )
                                )
                            }
                        ),
                    )
                )
            }
        )

        val rootFields = linkedMapOf<String, JsonValue>(
            "schemaVersion" to JsonValue.of(schemaVersion),
        )
        updatedAt?.let { rootFields["updatedAt"] = JsonValue.of(it) }
        rootFields["defaults"] = JsonValue.Obj(
            linkedMapOf(
                "healthCheckFunction" to JsonValue.of(defaults.healthCheckFunction),
                "versionFunction" to JsonValue.of(defaults.versionFunction),
                "businessFunction" to JsonValue.of(defaults.businessFunction),
            )
        )
        rootFields["plugins"] = pluginsArray
        return JsonValue.Obj(rootFields)
    }

    /** 序列化为人可读（两空格缩进）的 JSON 文本。 */
    fun serialize(pretty: Boolean = true): String = Json.write(toJsonValue(), pretty)

    companion object {

        const val SUPPORTED_SCHEMA_VERSION = 1

        fun empty(): PluginManifest = PluginManifest()

        /** 从 JSON 文本解析清单。解析或校验失败抛出 [ManifestParseException] / [SchemaValidationException]。 */
        fun parse(text: String): PluginManifest {
            val root = try {
                Json.parse(text)
            } catch (e: com.hotengine.client.json.JsonParseException) {
                throw com.hotengine.client.errors.ManifestParseException(
                    "manifest is not valid JSON: ${e.message}", e
                )
            }

            if (root !is JsonValue.Obj) {
                throw SchemaValidationException("manifest root must be a JSON object")
            }

            val schemaVersion = requireIntField(root, "schemaVersion")
            if (schemaVersion != SUPPORTED_SCHEMA_VERSION) {
                throw SchemaValidationException(
                    "unsupported manifest schemaVersion $schemaVersion, expected $SUPPORTED_SCHEMA_VERSION"
                )
            }

            val defaults = root["defaults"]?.let { parseDefaults(it) } ?: ManifestDefaults()

            val pluginsNode = root["plugins"]
                ?: throw SchemaValidationException("manifest is missing required field 'plugins'")
            if (pluginsNode !is JsonValue.Arr) {
                throw SchemaValidationException("'plugins' must be an array")
            }

            val entries = LinkedHashMap<String, PluginEntry>()
            for ((index, node) in pluginsNode.items.withIndex()) {
                val entry = parseEntry(node, index, defaults)
                if (entries.containsKey(entry.id)) {
                    throw SchemaValidationException("duplicate plugin id '${entry.id}' at plugins[$index]")
                }
                entries[entry.id] = entry
            }

            val updatedAt = (root["updatedAt"] as? JsonValue.Str)?.value
            return PluginManifest(
                schemaVersion = schemaVersion,
                updatedAt = updatedAt,
                defaults = defaults,
                entries = entries,
            )
        }

        private fun parseDefaults(node: JsonValue): ManifestDefaults {
            if (node !is JsonValue.Obj) {
                throw SchemaValidationException("'defaults' must be an object")
            }
            return ManifestDefaults(
                healthCheckFunction = requireFunctionName(node, "healthCheckFunction", ManifestDefaults.DEFAULT_HEALTH_CHECK),
                versionFunction = requireFunctionName(node, "versionFunction", ManifestDefaults.DEFAULT_VERSION),
                businessFunction = requireFunctionName(node, "businessFunction", ManifestDefaults.DEFAULT_BUSINESS),
            )
        }

        private fun requireFunctionName(node: JsonValue.Obj, field: String, fallback: String): String {
            val value = node[field] ?: return fallback
            if (value !is JsonValue.Str || value.value.isBlank()) {
                throw SchemaValidationException("defaults.$field must be a non-empty string")
            }
            if (value.value.any { it.isWhitespace() }) {
                throw SchemaValidationException("defaults.$field must not contain whitespace")
            }
            return value.value
        }

        private fun parseEntry(node: JsonValue, index: Int, defaults: ManifestDefaults): PluginEntry {
            if (node !is JsonValue.Obj) {
                throw SchemaValidationException("plugins[$index] must be an object")
            }
            val id = requireString(node, "id", index)
            validateId(id)

            val version = requireString(node, "version", index)
            val policyName = requireString(node, "updatePolicy", index)
            val policy = UpdatePolicy.fromWireName(policyName)
                ?: throw SchemaValidationException(
                    "plugins[$index].updatePolicy '$policyName' is not one of ${UpdatePolicy.entries.map { it.wireName }}"
                )

            val patchHotUpdate = when (val flag = node["patchHotUpdate"] ?: JsonValue.of(true)) {
                is JsonValue.Bool -> flag.value
                else -> throw SchemaValidationException("plugins[$index].patchHotUpdate must be a boolean")
            }

            val historyNode = node["history"] ?: JsonValue.Arr(mutableListOf())
            if (historyNode !is JsonValue.Arr) {
                throw SchemaValidationException("plugins[$index].history must be an array")
            }
            val history = historyNode.items.mapIndexed { hIndex, eventNode ->
                parseHistoryEvent(eventNode, "plugins[$index].history[$hIndex]")
            }

            return PluginEntry(
                id = id,
                business = optionalString(node, "business"),
                version = version,
                updatePolicy = policy,
                patchHotUpdate = patchHotUpdate,
                sourceUri = optionalString(node, "sourceUri"),
                sourceSha256 = normalizeChecksum(node, "sourceSha256", index),
                installedVersion = optionalString(node, "installedVersion"),
                installedPath = optionalString(node, "installedPath"),
                installedSha256 = normalizeChecksum(node, "installedSha256", index),
                declaredAt = requireString(node, "declaredAt", index),
                updatedAt = requireString(node, "updatedAt", index),
                history = history,
            )
        }

        private fun parseHistoryEvent(node: JsonValue, path: String): HistoryEvent {
            if (node !is JsonValue.Obj) {
                throw SchemaValidationException("$path must be an object")
            }
            val at = (node["at"] as? JsonValue.Str)?.value
                ?: throw SchemaValidationException("$path.at must be a string")
            val action = (node["action"] as? JsonValue.Str)?.value
                ?: throw SchemaValidationException("$path.action must be a string")
            val result = (node["result"] as? JsonValue.Str)?.value
                ?: throw SchemaValidationException("$path.result must be a string")
            return HistoryEvent(
                at = at,
                action = action,
                fromVersion = optionalString(node, "fromVersion"),
                toVersion = optionalString(node, "toVersion"),
                result = result,
                detail = optionalString(node, "detail"),
            )
        }

        private fun requireString(node: JsonValue.Obj, field: String, index: Int): String {
            val value = node[field]
                ?: throw SchemaValidationException("plugins[$index] is missing required field '$field'")
            if (value !is JsonValue.Str || value.value.isBlank()) {
                throw SchemaValidationException("plugins[$index].$field must be a non-empty string")
            }
            return value.value
        }

        private fun optionalString(node: JsonValue.Obj, field: String): String? {
            val value = node[field] ?: return null
            if (value is JsonValue.Null) return null
            if (value !is JsonValue.Str) {
                throw SchemaValidationException(".$field must be a string or null")
            }
            return value.value.ifEmpty { null }
        }

        private fun normalizeChecksum(node: JsonValue.Obj, field: String, index: Int): String? {
            val raw = optionalString(node, field) ?: return null
            val normalized = try {
                Checksum.normalize(raw)
            } catch (e: InvalidInputException) {
                throw SchemaValidationException("plugins[$index].$field: ${e.message}")
            }
            return normalized
        }

        private fun requireIntField(root: JsonValue.Obj, field: String): Int {
            val value = root[field]
                ?: throw SchemaValidationException("manifest is missing required field '$field'")
            if (value !is JsonValue.Number) {
                throw SchemaValidationException(".$field must be a number")
            }
            return try {
                value.toInt()
            } catch (e: NumberFormatException) {
                throw SchemaValidationException(".$field is not a valid integer")
            }
        }

        private fun validateId(id: String) {
            if (!id.matches(Regex("^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")) ||
                id.contains("..") || id.contains('/') || id.contains('\\')
            ) {
                throw SchemaValidationException(
                    "plugin id '$id' is invalid: allowed [A-Za-z0-9][A-Za-z0-9._-], no separators"
                )
            }
        }
    }
}
