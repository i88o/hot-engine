package com.hotengine.client.integration

import com.hotengine.client.core.AvailableUpdate
import com.hotengine.client.core.HotUpdateClient
import com.hotengine.client.core.UpdateFeed
import com.hotengine.client.engine.CabiHotEnginePort
import com.hotengine.client.engine.EnginePortProvider
import com.hotengine.client.engine.UniffiHotEnginePort
import com.hotengine.client.policy.UpdatePolicy
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Assumptions
import org.junit.jupiter.api.DisplayName
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path

/**
 * 真引擎集成测试（企业级 IT）：
 *
 * 使用 cargo 构建出的真实原生库（UniFFI cdylib + C ABI cdylib）与
 * examples/wasm-plugin/artifacts 下的真实 Wasm 插件（业务=Coupon）跑通：
 * - 加载 / 版本查询 / 业务识别 / 健康检查；
 * - Generation 热更（v1 → v2）；
 * - 坏包（broken.wasm）热更失败自动保留旧版本；
 * - 客户端全链路（声明 → 自动补丁 → call）。
 *
 * 原生库缺失时自动跳过（Assumption），保证无 Rust 环境时单测仍可运行。
 */
@DisplayName("真引擎集成（UniFFI 优先 + C ABI 兜底）")
class NativeEngineIT {

    // --------------------------------------------------
    // 环境探测
    // --------------------------------------------------

    /** 从当前目录向上找到项目根（包含 examples/wasm-plugin/artifacts）。 */
    private fun projectRoot(): Path {
        var dir = Path.of("").toAbsolutePath()
        repeat(6) {
            if (Files.isDirectory(dir.resolve("examples/wasm-plugin/artifacts"))) return dir
            dir = dir.parent ?: return@repeat
        }
        throw IllegalStateException("cannot locate project root from ${Path.of("").toAbsolutePath()}")
    }

    /** 原生库目录（target/release 或 target/debug），并配置 jna.library.path。 */
    private fun nativeDir(): Path {
        val root = projectRoot()
        val env = System.getenv("HOT_ENGINE_NATIVE_DIR")
        val candidates = mutableListOf<Path>()
        if (!env.isNullOrBlank()) candidates.add(Path.of(env))
        candidates.add(root.resolve("target/release"))
        candidates.add(root.resolve("target/debug"))

        for (dir in candidates) {
            if (Files.exists(dir.resolve("libhot_engine_uniffi.so"))) {
                // UniFFI（JNA）与 C ABI（JNA）共用 jna.library.path
                val previous = System.getProperty("jna.library.path")
                System.setProperty(
                    "jna.library.path",
                    if (previous.isNullOrBlank()) dir.toString() else "$previous:${dir}",
                )
                return dir
            }
        }
        Assumptions.assumeTrue(false, "native libs not built yet (cargo build --workspace --release)")
        throw IllegalStateException("unreachable")
    }

    private fun artifact(name: String): Path = projectRoot().resolve("examples/wasm-plugin/artifacts/$name")

    // --------------------------------------------------
    // UniFFI 主通道
    // --------------------------------------------------

    @Test
    @DisplayName("UniFFI：加载真实 Wasm + 版本/业务/健康检查")
    fun uniffiLoadAndCall(@TempDir tmp: Path) {
        nativeDir()
        val v1 = copyTo(tmp, artifact("v1.wasm"), "v1.wasm")
        UniffiHotEnginePort.create().use { engine ->
            engine.loadPlugin("coupon", v1.toString())
            assertTrue(engine.contains("coupon"))
            assertEquals(1, engine.pluginCount())

            val version = String(engine.call("coupon", "version"), StandardCharsets.UTF_8)
            assertTrue(version.isNotEmpty(), "plugin version should not be empty")

            val business = String(engine.call("coupon", "BusinessDescription"), StandardCharsets.UTF_8)
            assertEquals("Coupon", business)

            val health = String(engine.call("coupon", "health_check"), StandardCharsets.UTF_8)
            assertTrue(health.isNotEmpty())

            engine.unloadPlugin("coupon")
            assertFalse(engine.contains("coupon"))
        }
    }

    @Test
    @DisplayName("UniFFI：Generation 热更 v1→v2 成功")
    fun uniffiHotReload(@TempDir tmp: Path) {
        nativeDir()
        val v1 = copyTo(tmp, artifact("v1.wasm"), "v1.wasm")
        val v2 = copyTo(tmp, artifact("v2.wasm"), "v2.wasm")
        UniffiHotEnginePort.create().use { engine ->
            engine.loadPlugin("coupon", v1.toString())
            // 热更到 v2：引擎内部先做健康检查再原子切换
            engine.reloadPlugin("coupon", v2.toString(), "health_check", ByteArray(0))
            // 热更后插件仍可正常调用（新版本健康）
            val business = String(engine.call("coupon", "BusinessDescription"), StandardCharsets.UTF_8)
            assertEquals("Coupon", business)
        }
    }

    @Test
    @DisplayName("UniFFI：坏包热更失败保留旧版本")
    fun uniffiBrokenRollback(@TempDir tmp: Path) {
        nativeDir()
        val v1 = copyTo(tmp, artifact("v1.wasm"), "v1.wasm")
        val broken = copyTo(tmp, artifact("broken.wasm"), "broken.wasm")
        UniffiHotEnginePort.create().use { engine ->
            engine.loadPlugin("coupon", v1.toString())
            assertThrows(Exception::class.java) {
                engine.reloadPlugin("coupon", broken.toString(), "health_check", ByteArray(0))
            }
            // 旧版本仍然可用（自动回滚语义）
            assertTrue(engine.contains("coupon"))
            val business = String(engine.call("coupon", "BusinessDescription"), StandardCharsets.UTF_8)
            assertEquals("Coupon", business)
        }
    }

    // --------------------------------------------------
    // C ABI 兜底通道
    // --------------------------------------------------

    @Test
    @DisplayName("C ABI（JNA）：加载/调用/热更/卸载全链路")
    fun cabiFullFlow(@TempDir tmp: Path) {
        val native = nativeDir()
        val v1 = copyTo(tmp, artifact("v1.wasm"), "v1.wasm")
        val v2 = copyTo(tmp, artifact("v2.wasm"), "v2.wasm")
        CabiHotEnginePort(jnaLibraryPath = native.toString()).use { engine ->
            engine.loadPlugin("coupon", v1.toString())
            val business = String(engine.call("coupon", "BusinessDescription"), StandardCharsets.UTF_8)
            assertEquals("Coupon", business)

            engine.reloadPlugin("coupon", v2.toString(), "health_check", ByteArray(0))
            assertTrue(engine.contains("coupon"))
            engine.unloadPlugin("coupon")
            assertFalse(engine.contains("coupon"))
            assertEquals(0, engine.pluginCount())
        }
    }

    // --------------------------------------------------
    // 客户端全链路（真引擎）
    // --------------------------------------------------

    @Test
    @DisplayName("客户端全链路：声明→自动补丁热更→调用（真 Wasm）")
    fun clientEndToEnd(@TempDir tmp: Path) {
        val native = nativeDir()
        val v1 = copyTo(tmp, artifact("v1.wasm"), "v1.wasm")
        val v1p = copyTo(tmp, artifact("v2.wasm"), "v1.0.1.wasm") // 用 v2 工件模拟 1.0.1 补丁
        val engine = EnginePortProvider.createPreferred(jnaLibraryPath = native.toString()).first
        engine.use { port ->
            HotUpdateClient(
                manifestFile = tmp.resolve("hot-plugins.json"),
                storeRoot = tmp.resolve("store"),
                engine = port,
            ).use { client ->
                val entry = client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmSource(v1)
                        .version("1.0.0")
                        .business("Coupon")
                        .build(),
                )
                assertEquals("1.0.0", entry.installedVersion)

                val report = client.sync(
                    object : UpdateFeed {
                        override fun availableUpdates(): List<AvailableUpdate> = listOf(
                            AvailableUpdate(pluginId = "coupon", version = "1.0.1", wasmSource = v1p),
                        )
                    },
                )
                assertEquals(1, report.applied.size)
                assertEquals("1.0.1", client.entry("coupon")!!.installedVersion)
            }
        }
    }

    // --------------------------------------------------
    // 辅助
    // --------------------------------------------------

    private fun copyTo(tmp: Path, source: Path, name: String): Path {
        val target = tmp.resolve(name)
        Files.copy(source, target, java.nio.file.StandardCopyOption.REPLACE_EXISTING)
        return target
    }
}
