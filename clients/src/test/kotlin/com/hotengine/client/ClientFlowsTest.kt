package com.hotengine.client

import com.hotengine.client.core.AvailableUpdate
import com.hotengine.client.core.HotUpdateClient
import com.hotengine.client.core.UpdateFeed
import com.hotengine.client.errors.BusinessMismatchException
import com.hotengine.client.errors.ChecksumMismatchException
import com.hotengine.client.errors.ConflictException
import com.hotengine.client.errors.EngineOperationException
import com.hotengine.client.errors.NotDeclaredException
import com.hotengine.client.errors.PluginExistsException
import com.hotengine.client.errors.PluginNotFoundException
import com.hotengine.client.fake.FakeEnginePort
import com.hotengine.client.policy.UpdatePolicy
import com.hotengine.client.version.ChangeKind
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.DisplayName
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * 消费端编排器流程测试（企业级）：
 *
 * 覆盖核心业务规则：
 * 1. 未声明插件必须手动声明（declare 是唯一准入入口）；
 * 2. 注册过的（AUTO）自动热更；
 * 3. 一次性导入（ONE_TIME_IMPORT）：补丁自动热更、非补丁必须重新声明；
 * 4. MANUAL：一切更新都必须手动声明；
 * 5. JSON 清单管理、备份恢复、完整性核查、卸载、并发安全。
 */
@DisplayName("消费端编排流程（策略/清单/热更）")
class ClientFlowsTest {

    /** 构造带隔离存储的客户端。 */
    private fun newClient(
        tmp: Path,
        engine: FakeEnginePort,
        name: String = "main",
    ): HotUpdateClient =
        HotUpdateClient(
            manifestFile = tmp.resolve("$name.json"),
            storeRoot = tmp.resolve("$name-plugins"),
            engine = engine,
        )

    /** 固定字节的 feed。 */
    private class StaticFeed(private vararg val updates: AvailableUpdate) : UpdateFeed {
        override fun availableUpdates(): List<AvailableUpdate> = updates.toList()
    }

    private val v1 = "v1-wasm-bytes".toByteArray(StandardCharsets.UTF_8)
    private val v1p1 = "v1-wasm-bytes-patch".toByteArray(StandardCharsets.UTF_8)
    private val v2 = "v2-wasm-bytes".toByteArray(StandardCharsets.UTF_8)
    private val v3Major = "v3-wasm-bytes".toByteArray(StandardCharsets.UTF_8)

    // --------------------------------------------------
    // 声明准入
    // --------------------------------------------------

    @Test
    @DisplayName("declare：AUTO 插件声明成功并进入引擎")
    fun declareAutoHappyPath(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                val entry = client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1)
                        .version("1.0.0")
                        .business("Coupon")
                        .build(),
                )
                assertEquals("1.0.0", entry.installedVersion)
                assertTrue(engine.contains("coupon"))
                assertEquals("coupon", client.entry("coupon")!!.id)
            }
        }
    }

    @Test
    @DisplayName("declare：重复声明被拒绝")
    fun declareDuplicateRejected(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                val request = com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                    .wasmBytes(v1)
                    .version("1.0.0")
                    .business("Coupon")
                    .build()
                client.declare(request)
                assertThrows(PluginExistsException::class.java) { client.declare(request) }
            }
        }
    }

    @Test
    @DisplayName("declare：业务识别不匹配被拒绝")
    fun declareBusinessMismatch(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            engine.businessDescription = "Payment"
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                assertThrows(BusinessMismatchException::class.java) {
                    client.declare(
                        com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                            .wasmBytes(v1)
                            .version("1.0.0")
                            .business("Coupon")
                            .build(),
                    )
                }
            }
        }
    }

    @Test
    @DisplayName("declare：SHA-256 强校验失败被拒绝")
    fun declareChecksumMismatch(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                assertThrows(ChecksumMismatchException::class.java) {
                    client.declare(
                        com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                            .wasmBytes(v1)
                            .version("1.0.0")
                            .business("Coupon")
                            .expectedSha256("00".repeat(32))
                            .build(),
                    )
                }
            }
        }
    }

    // --------------------------------------------------
    // 自动热更（sync）
    // --------------------------------------------------

    @Test
    @DisplayName("sync：AUTO 全自动热更；未声明插件 SKIPPED(NOT_DECLARED)")
    fun syncAutoAndUndeclared(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1)
                        .version("1.0.0")
                        .business("Coupon")
                        .build(),
                )
                val report = client.sync(
                    StaticFeed(
                        AvailableUpdate(pluginId = "coupon", version = "1.0.1", wasmBytes = v1p1),
                        AvailableUpdate(pluginId = "ghost", version = "9.9.9", wasmBytes = v2),
                    ),
                )
                assertEquals(1, report.applied.size)
                assertEquals("1.0.1", report.applied.single().version)
                assertEquals(ChangeKind.PATCH, report.applied.single().changeKind)

                assertEquals(1, report.skipped.size)
                assertTrue(report.skipped.single().detail!!.contains("manual declaration"))
                assertFalse(engine.contains("ghost"))
                // 热更后引擎使用新工件
                assertTrue(engine.versions["coupon"]!!.contains("1.0.1"))
            }
        }
    }

    @Test
    @DisplayName("sync：ONE_TIME_IMPORT 补丁自动热更、MINOR/MAJOR 跳过")
    fun syncOneTimeImportPolicy(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("oneoff", UpdatePolicy.ONE_TIME_IMPORT)
                        .wasmBytes(v1)
                        .version("1.0.0")
                        .business("Coupon")
                        .patchHotUpdate(true)
                        .build(),
                )
                val report = client.sync(
                    StaticFeed(
                        AvailableUpdate(pluginId = "oneoff", version = "1.0.1", wasmBytes = v1p1),
                        AvailableUpdate(pluginId = "oneoff", version = "1.1.0", wasmBytes = v2),
                        AvailableUpdate(pluginId = "oneoff", version = "2.0.0", wasmBytes = v3Major),
                    ),
                )
                assertEquals(1, report.applied.size)
                assertEquals("1.0.1", report.applied.single().version)
                assertEquals(2, report.skipped.size)
                assertTrue(engine.versions["oneoff"]!!.contains("1.0.1"))
            }
        }
    }

    @Test
    @DisplayName("sync：MANUAL 插件连补丁也不自动应用")
    fun syncManualAllSkipped(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("gate", UpdatePolicy.MANUAL)
                        .wasmBytes(v1)
                        .version("1.0.0")
                        .business("Coupon")
                        .build(),
                )
                val report = client.sync(
                    StaticFeed(AvailableUpdate(pluginId = "gate", version = "1.0.1", wasmBytes = v1p1)),
                )
                assertEquals(1, report.skipped.size)
                assertTrue(engine.versions["gate"]!!.contains("1.0.0"))
            }
        }
    }

    @Test
    @DisplayName("sync：坏包失败不影响其余更新（failed 隔离）")
    fun syncFailureIsolation(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("a", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("b", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                // 注入一次 reload 失败（模拟坏包健康检查不过）
                engine.failNextReloadWith =
                    EngineOperationException("candidate failed health check", com.hotengine.client.errors.ErrorCode.ENGINE_HEALTH_CHECK_FAILED)

                val report = client.sync(
                    StaticFeed(
                        AvailableUpdate(pluginId = "a", version = "1.0.1", wasmBytes = v1p1),
                        AvailableUpdate(pluginId = "b", version = "1.0.1", wasmBytes = v1p1),
                    ),
                )
                assertEquals(1, report.failed.size)
                assertEquals("a", report.failed.single().pluginId)
                assertEquals(1, report.applied.size)
                assertEquals("b", report.applied.single().pluginId)
            }
        }
    }

    // --------------------------------------------------
    // 补丁闸门（applyPatch）
    // --------------------------------------------------

    @Test
    @DisplayName("applyPatch：ONE_TIME_IMPORT 接受补丁、拒绝非补丁并提示手动声明")
    fun patchGate(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("oneoff", UpdatePolicy.ONE_TIME_IMPORT)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                // PATCH：放行
                client.applyPatch("oneoff", wasmBytes = v1p1, toVersion = "1.0.2")
                assertTrue(engine.versions["oneoff"]!!.contains("1.0.2"))

                // MINOR：拒绝，提示用 declareUpdate
                val e = assertThrows(ConflictException::class.java) {
                    client.applyPatch("oneoff", wasmBytes = v2, toVersion = "1.1.0")
                }
                assertTrue(e.message!!.contains("declareUpdate"))
            }
        }
    }

    @Test
    @DisplayName("applyPatch：MANUAL 插件补丁被策略拒绝（NotDeclaredException）")
    fun patchManualRejected(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("gate", UpdatePolicy.MANUAL)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                assertThrows(NotDeclaredException::class.java) {
                    client.applyPatch("gate", wasmBytes = v1p1, toVersion = "1.0.1")
                }
            }
        }
    }

    @Test
    @DisplayName("applyPatch：目标版本必须更新（回退被拒绝）")
    fun patchRejectRollback(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                assertThrows(ConflictException::class.java) {
                    client.applyPatch("coupon", wasmBytes = v1p1, toVersion = "0.9.0")
                }
            }
        }
    }

    // --------------------------------------------------
    // 手动声明更新（declareUpdate）
    // --------------------------------------------------

    @Test
    @DisplayName("declareUpdate：MANUAL 插件手动更新成功")
    fun declareUpdateManual(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("gate", UpdatePolicy.MANUAL)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                val entry = client.declareUpdate(
                    com.hotengine.client.core.UpdateRequest.builder("gate")
                        .wasmBytes(v2).toVersion("2.0.0").business("Coupon").build(),
                )
                assertEquals("2.0.0", entry.installedVersion)
                assertTrue(engine.versions["gate"]!!.contains("2.0.0"))
            }
        }
    }

    @Test
    @DisplayName("declareUpdate：未知插件报 PluginNotFoundException")
    fun declareUpdateUnknownPlugin(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                assertThrows(PluginNotFoundException::class.java) {
                    client.declareUpdate(
                        com.hotengine.client.core.UpdateRequest.builder("ghost")
                            .wasmBytes(v2).toVersion("1.0.0").build(),
                    )
                }
            }
        }
    }

    // --------------------------------------------------
    // 启动恢复与清单自愈
    // --------------------------------------------------

    @Test
    @DisplayName("boot：重启后从清单恢复插件进引擎")
    fun bootReconcile(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            val client = HotUpdateClient(tmp.resolve("m.json"), tmp.resolve("store"), engine)
            client.declare(
                com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                    .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
            )
            client.close()
        }
        // 新进程 / 新引擎
        FakeEnginePort().use { freshEngine ->
            HotUpdateClient(tmp.resolve("m.json"), tmp.resolve("store"), freshEngine).use { client ->
                val report = client.boot()
                assertEquals(1, report.restoredCount)
                assertTrue(freshEngine.contains("coupon"))
            }
        }
    }

    @Test
    @DisplayName("boot：主清单损坏时从 .bak 备份恢复")
    fun bootManifestRecovery(@TempDir tmp: Path) {
        val manifestFile = tmp.resolve("m.json")
        val store = tmp.resolve("store")
        FakeEnginePort().use { engine ->
            HotUpdateClient(manifestFile, store, engine).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
            }
        }
        // 破坏主清单
        Files.writeString(manifestFile, "{ this is not json !!!")
        // .bak 由客户端维护，仍存在
        assertTrue(Files.exists(tmp.resolve("m.json.bak")))

        FakeEnginePort().use { freshEngine ->
            HotUpdateClient(manifestFile, store, freshEngine).use { client ->
                val report = client.boot()
                assertTrue(report.restoredCount >= 1)
                assertTrue(freshEngine.contains("coupon"))
            }
        }
    }

    // --------------------------------------------------
    // 完整性核查 / 卸载
    // --------------------------------------------------

    @Test
    @DisplayName("verifyIntegrity：工件被篡改时上报问题")
    fun integrityDetectsTampering(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                // 篡改已安装工件
                val artifact = client.entry("coupon")!!.installedPath!!
                Files.writeString(tmp.resolve("store").resolve(artifact), "tampered!!!")
                val issues = client.verifyIntegrity()
                assertTrue(issues.isNotEmpty())
                assertTrue(issues.first().detail.contains("sha256"))
            }
        }
    }

    @Test
    @DisplayName("uninstall：卸载后引擎与清单同时移除")
    fun uninstallRemovesEverything(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                client.uninstall("coupon")
                assertFalse(engine.contains("coupon"))
                assertEquals(null, client.entry("coupon"))
            }
        }
    }

    // --------------------------------------------------
    // 并发
    // --------------------------------------------------

    @Test
    @DisplayName("并发：热更期间 call() 不阻塞、最终一致")
    fun concurrencyCallDuringHotUpdate(@TempDir tmp: Path) {
        FakeEnginePort().use { engine ->
            HotUpdateClient(
                tmp.resolve("m.json"),
                tmp.resolve("store"),
                engine,
            ).use { client ->
                client.declare(
                    com.hotengine.client.core.DeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                        .wasmBytes(v1).version("1.0.0").business("Coupon").build(),
                )
                val pool = Executors.newFixedThreadPool(4)
                val startGate = CountDownLatch(1)
                val done = CountDownLatch(3)
                var callErrors = 0
                // 1 个 sync + 2 个并发 call
                pool.submit {
                    startGate.await()
                    try {
                        client.sync(
                            StaticFeed(AvailableUpdate(pluginId = "coupon", version = "1.0.1", wasmBytes = v1p1)),
                        )
                    } finally {
                        done.countDown()
                    }
                }
                repeat(2) {
                    pool.submit {
                        startGate.await()
                        try {
                            engine.call("coupon", "health_check")
                        } catch (t: Throwable) {
                            callErrors++
                        } finally {
                            done.countDown()
                        }
                    }
                }
                startGate.countDown()
                assertTrue(done.await(30, TimeUnit.SECONDS))
                pool.shutdownNow()
                assertEquals("1.0.1", client.entry("coupon")!!.installedVersion)
                assertEquals(0, callErrors)
            }
        }
    }
}
