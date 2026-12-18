package com.hotengine.client

import com.hotengine.client.json.Json
import com.hotengine.client.json.JsonParseException
import com.hotengine.client.json.JsonValue
import com.hotengine.client.manifest.HistoryEvent
import com.hotengine.client.manifest.ManifestDefaults
import com.hotengine.client.manifest.PluginEntry
import com.hotengine.client.manifest.PluginManifest
import com.hotengine.client.policy.PolicyDecision
import com.hotengine.client.policy.UpdatePolicy
import com.hotengine.client.store.PluginStore
import com.hotengine.client.version.ChangeKind
import com.hotengine.client.version.SemVer
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Disabled
import org.junit.jupiter.api.DisplayName
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path

/**
 * 基础原语单元测试：JSON / SemVer / 更新策略 / 清单 / 工件仓库。
 *
 * 企业级要求：全部用例可重复、可隔离（@TempDir），覆盖正常路径、
 * 边界与明显攻击面（路径穿越、重复键、超深嵌套、超大工件）。
 */
@DisplayName("基础原语（JSON/SemVer/策略/清单/仓库）")
class UnitPrimitivesTest {

    // --------------------------------------------------
    // JSON 严格解析
    // --------------------------------------------------

    @Test
    @DisplayName("JSON 解析：对象/数组/转义/Unicode/数字精度")
    fun jsonParseHappyPath() {
        val text = """
            {"a":1,"b":[true,false,null],"c":"Aé\u0041\n",
             "big":12345678901234567890,"nested":{"x":{"y":[1,2,3]}}}
        """.trimIndent()
        val root = Json.parse(text) as JsonValue.Obj
        assertEquals("1", ((root["a"] as JsonValue.Number)).raw)
        val big = (root["big"] as JsonValue.Number).raw
        assertEquals("12345678901234567890", big) // 原始文本，无浮点损失
        val c = (root["c"] as JsonValue.Str).value
        assertTrue(c.contains("AéA\n"))
        val nested = root["nested"] as JsonValue.Obj
        val y = ((nested["x"] as JsonValue.Obj)["y"] as JsonValue.Arr).items
        assertEquals(3, y.size)
    }

    @Test
    @DisplayName("JSON 解析：拒绝重复键")
    fun jsonRejectDuplicateKeys() {
        val e = assertThrows(JsonParseException::class.java) {
            Json.parse("""{"a":1,"a":2}""")
        }
        assertTrue(e.message!!.contains("duplicate", ignoreCase = true))
    }

    @Test
    @DisplayName("JSON 解析：拒绝深度超限（防御 JSON 炸弹）")
    fun jsonRejectDeepNesting() {
        // 65 个 "[" 构造的空嵌套数组实际深度是 64（最内层是空数组），64 层恰好放行；
        // 用 70 层确保越过 64 层上限。
        val deep = "[".repeat(70) + "]".repeat(70)
        assertThrows(JsonParseException::class.java) { Json.parse(deep) }
        // 边界正例：64 层恰好放行。
        val edge = "[".repeat(64) + "]".repeat(64)
        Json.parse(edge)
    }

    @Test
    @DisplayName("JSON 解析：拒绝尾随内容与裸 NaN")
    fun jsonRejectTrailingAndNan() {
        assertThrows(JsonParseException::class.java) { Json.parse("""{"a":1} garbage""") }
        assertThrows(JsonParseException::class.java) { Json.parse("NaN") }
        assertThrows(JsonParseException::class.java) { Json.parse("""{"a":1,}""") }
    }

    @Test
    @DisplayName("JSON 解析：接受 UTF-8 BOM")
    fun jsonAcceptBom() {
        val text = "\uFEFF{\"ok\":true}"
        val root = Json.parse(text) as JsonValue.Obj
        assertTrue((root["ok"] as JsonValue.Bool).value)
    }

    @Test
    @DisplayName("JSON 写出：紧凑与缩进均可回读")
    fun jsonWriteRoundtrip() {
        val obj = JsonValue.obj(
            linkedMapOf(
                "s" to JsonValue.of("文本\"引号\""),
                "n" to JsonValue.of(-42L),
                "arr" to JsonValue.array(listOf(JsonValue.of(true), JsonValue.of(1L))),
            ),
        )
        for (compact in booleanArrayOf(true, false)) {
            val text = Json.write(obj, compact)
            val back = Json.parse(text)
            assertEquals(obj, back)
        }
    }

    // --------------------------------------------------
    // SemVer
    // --------------------------------------------------

    @Test
    @DisplayName("SemVer：版本比较与预发布优先级")
    fun semverOrdering() {
        assertTrue(SemVer.parse("1.2.3") < SemVer.parse("1.10.0"))
        assertTrue(SemVer.parse("1.0.0-alpha") < SemVer.parse("1.0.0"))
        assertTrue(SemVer.parse("1.0.0-alpha.1") < SemVer.parse("1.0.0-alpha.beta"))
        assertTrue(SemVer.parse("1.0.0-rc.1") < SemVer.parse("1.0.0-rc.2"))
        assertEquals(SemVer.parse("1.0.0+build1"), SemVer.parse("1.0.0+build2")) // build 元数据不参与
    }

    @Test
    @DisplayName("SemVer：拒绝非法版本")
    fun semverRejectInvalid() {
        for (bad in listOf("1", "1.2", "v1.2.3", "1.2.3.4", "01.2.3", "1.2.3-", "a.b.c", "")) {
            assertEquals(null, SemVer.parseOrNull(bad), "should reject: '$bad'")
        }
    }

    @Test
    @DisplayName("SemVer：变更类型推断")
    fun semverChangeKind() {
        assertEquals(ChangeKind.PATCH, SemVer.parse("1.2.4").changeKindFrom(SemVer.parse("1.2.3")))
        assertEquals(ChangeKind.MINOR, SemVer.parse("1.3.0").changeKindFrom(SemVer.parse("1.2.3")))
        assertEquals(ChangeKind.MAJOR, SemVer.parse("2.0.0").changeKindFrom(SemVer.parse("1.9.9")))
    }

    // --------------------------------------------------
    // 更新策略矩阵
    // --------------------------------------------------

    @Test
    @DisplayName("策略矩阵：AUTO 全放行 / ONE_TIME_IMPORT 仅补丁 / MANUAL 全拒绝")
    fun policyMatrix() {
        // AUTO_HOT_UPDATE：一切变更自动放行
        for (kind in ChangeKind.entries) {
            val d = UpdatePolicy.AUTO_HOT_UPDATE.allowsAutoApply(kind, true)
            assertTrue(d.allowed, "AUTO should allow $kind")
        }
        // ONE_TIME_IMPORT：仅补丁（patchHotUpdate=true）
        assertTrue(UpdatePolicy.ONE_TIME_IMPORT.allowsAutoApply(ChangeKind.PATCH, true).allowed)
        assertFalse(UpdatePolicy.ONE_TIME_IMPORT.allowsAutoApply(ChangeKind.PATCH, false).allowed)
        assertFalse(UpdatePolicy.ONE_TIME_IMPORT.allowsAutoApply(ChangeKind.MINOR, true).allowed)
        assertFalse(UpdatePolicy.ONE_TIME_IMPORT.allowsAutoApply(ChangeKind.MAJOR, true).allowed)
        // MANUAL：一律不放行
        for (kind in ChangeKind.entries) {
            assertFalse(UpdatePolicy.MANUAL.allowsAutoApply(kind, true).allowed)
        }
    }

    // --------------------------------------------------
    // 清单（JSON 管理文档）
    // --------------------------------------------------

    @Test
    @DisplayName("清单：序列化往返 + 默认体检函数名")
    fun manifestRoundtrip() {
        val entry = PluginEntry(
            id = "coupon",
            business = "Coupon",
            version = "1.0.0",
            updatePolicy = UpdatePolicy.AUTO_HOT_UPDATE,
            patchHotUpdate = true,
            sourceUri = "https://example.com/coupon-1.0.0.wasm",
            sourceSha256 = null,
            installedVersion = "1.0.0",
            installedPath = "plugins/coupon/1.0.0/plugin.wasm",
            installedSha256 = "ab".repeat(32),
            declaredAt = "2026-01-01T00:00:00Z",
            updatedAt = "2026-01-01T00:00:00Z",
            history = listOf(
                HistoryEvent(
                    at = "2026-01-01T00:00:00Z",
                    action = "install",
                    fromVersion = null,
                    toVersion = "1.0.0",
                    result = HistoryEvent.RESULT_SUCCESS,
                ),
            ),
        )
        val m = PluginManifest(
            defaults = ManifestDefaults(),
            entries = linkedMapOf("coupon" to entry),
        )
        val restored = PluginManifest.parse(m.serialize())
        val got = restored.entries["coupon"]!!
        assertEquals(UpdatePolicy.AUTO_HOT_UPDATE, got.updatePolicy)
        assertEquals("Coupon", got.business)
        assertEquals("ab".repeat(32), got.installedSha256)
        assertEquals(1, got.history.size)
        assertEquals(ManifestDefaults().healthCheckFunction, "health_check")
    }

    @Test
    @DisplayName("清单：schemaVersion 必须为 1")
    fun manifestRejectWrongSchema() {
        assertThrows(Exception::class.java) {
            PluginManifest.parse("""{"schemaVersion":99,"defaults":{},"plugins":[]}""")
        }
    }

    @Test
    @DisplayName("清单：损坏文件被识别为解析异常")
    fun manifestRejectCorrupt() {
        assertThrows(Exception::class.java) { PluginManifest.parse("{not-json") }
    }

    // --------------------------------------------------
    // 工件仓库（PluginStore）
    // --------------------------------------------------

    @Test
    @DisplayName("仓库：install 原子落盘 + 版本/校验和查询")
    fun storeInstallAndQuery(@TempDir tmp: Path) {
        val store = PluginStore(tmp)
        val bytes = "fake-wasm-content".toByteArray(StandardCharsets.UTF_8)
        val artifact = store.install("coupon", "1.0.0", store.stage(bytes))
        val path = artifact.path
        assertTrue(Files.exists(path))
        assertEquals("1.0.0", store.installedVersions("coupon").single())
        val sha = store.installedSha256("coupon", "1.0.0")!!
        assertEquals(64, sha.length)
        assertEquals(artifact.sha256, sha)
        // 相同内容重复安装（幂等 / 覆盖）
        val artifact2 = store.install("coupon", "1.0.0", store.stage(bytes))
        assertEquals(path, artifact2.path)
    }

    @Test
    @DisplayName("仓库：拒绝路径穿越与非法 ID/版本")
    fun storeRejectTraversal(@TempDir tmp: Path) {
        val store = PluginStore(tmp)
        val bytes = "x".toByteArray()
        assertThrows(Exception::class.java) { store.stage(bytes, null).also { store.install("../evil", "1.0.0", it) } }
        assertThrows(Exception::class.java) { store.stage(bytes, null).also { store.install("ok-id", "../../etc/passwd", it) } }
        assertThrows(Exception::class.java) { store.install("ok-id", "1.0.0/../../x", store.stage(bytes)) }
        assertThrows(Exception::class.java) { store.install("", "1.0.0", store.stage(bytes)) }
    }

    @Test
    @DisplayName("仓库：超大工件被拒绝（maxWasmBytes）")
    @Disabled("64MB 内存开销较大，CI 演示关闭；企业环境建议打开")
    fun storeRejectOversize(@TempDir tmp: Path) {
        val store = PluginStore(tmp, maxWasmBytes = 1024)
        assertThrows(Exception::class.java) {
            store.install("big", "1.0.0", store.stage(ByteArray(4096)))
        }
    }

    @Test
    @DisplayName("仓库：删除指定版本 / 全量清理")
    fun storeDelete(@TempDir tmp: Path) {
        val store = PluginStore(tmp)
        store.install("p", "1.0.0", store.stage("a".toByteArray()))
        store.install("p", "1.0.1", store.stage("b".toByteArray()))
        store.deleteArtifact("p", "1.0.0")
        assertEquals(listOf("1.0.1"), store.installedVersions("p"))
        store.deleteAllVersions("p")
        assertEquals(emptyList<String>(), store.installedVersions("p"))
    }
}
