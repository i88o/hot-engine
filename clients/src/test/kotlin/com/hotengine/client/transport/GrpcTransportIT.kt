package com.hotengine.client.transport

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Assumptions
import org.junit.jupiter.api.DisplayName
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.net.ServerSocket
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.TimeUnit

/**
 * 跨语言 gRPC 传输集成测试（企业级 IT）：
 *
 * - Kotlin [GrpcUpdateFeed] ↔ Python 参考服务端（clients/python/hot_engine_client/grpc_server.py）；
 * - 覆盖 CheckUpdates / DownloadPlugin（分块 + SHA-256 校验）/ ReportStatus / GetManifest；
 * - 同时验证 [JsonFileUpdateFeed]（临时调试 JSON）。
 *
 * Python / grpcio 缺失时自动跳过。
 */
@DisplayName("跨语言 gRPC 传输（Kotlin ↔ Python 参考服务端）")
class GrpcTransportIT {

    @Test
    @DisplayName("gRPC：CheckUpdates + DownloadPlugin + ReportStatus")
    fun grpcEndToEnd(@TempDir tmp: Path) {
        val repo = prepareRepo(tmp.resolve("repo"))
        val downloadDir = tmp.resolve("downloads")

        val server = startPythonServer(repo, tmp)
        try {
            // 等待端口就绪
            waitUntilAlive(server.port, timeoutSec = 30)

            GrpcUpdateFeed(
                target = "127.0.0.1:${server.port}",
                clientId = "kotlin-it",
                downloadDir = downloadDir,
            ).use { feed ->
                val updates = feed.availableUpdates()
                assertTrue(updates.size >= 2, "expect at least 2 updates from catalog")

                val coupon = updates.first { it.pluginId == "coupon" }
                assertEquals("1.0.1", coupon.version)
                assertTrue(coupon.isPatch == true)

                // 未给直链 → 已走 DownloadPlugin 落盘 + SHA-256 校验
                val downloaded = coupon.wasmSource!!
                assertTrue(Files.exists(downloaded), "chunked download should land on disk")

                // GetManifest
                val manifest = feed.getManifestRaw()
                assertTrue(manifest.pluginsCount >= 2)

                // ReportStatus
                val accepted = feed.reportStatus(
                    listOf("coupon" to ("1.0.1" to ("APPLIED" to ""))),
                )
                assertTrue(accepted)
            }
        } finally {
            server.process.destroy()
            server.process.waitFor(5, TimeUnit.SECONDS)
        }
    }

    @Test
    @DisplayName("JSON 调试传输：从本地文件拉取更新")
    fun jsonDebugFeed(@TempDir tmp: Path) {
        val feedFile = tmp.resolve("debug-feed.json")
        Files.writeString(
            feedFile,
            """
            {"updates":[
              {"pluginId":"coupon","version":"1.0.1","isPatch":true,"wasmBytesBase64":"AA=="},
              {"pluginId":"report","version":"2.1.0"}
            ]}
            """.trimIndent(),
        )
        val updates = JsonFileUpdateFeed(feedFile).availableUpdates()
        assertEquals(2, updates.size)
        assertEquals("1.0.1", updates[0].version)
        assertEquals(true, updates[0].isPatch)
        assertTrue(updates[0].wasmBytes!!.contentEquals(byteArrayOf(0)))
        assertEquals(null, updates[1].wasmBytes)
    }

    // --------------------------------------------------
    // 辅助
    // --------------------------------------------------

    /** 构造测试仓库：catalog.json + wasm 工件。 */
    private fun prepareRepo(repo: Path): Path {
        val root = projectRoot()
        val artifacts = root.resolve("examples/wasm-plugin/artifacts")
        val wasmDir = repo.resolve("wasm")
        Files.createDirectories(wasmDir)

        val v1 = artifacts.resolve("v1.wasm")
        val v2 = artifacts.resolve("v2.wasm")
        Assumptions.assumeTrue(Files.exists(v1) && Files.exists(v2), "wasm artifacts missing")

        Files.copy(v1, wasmDir.resolve("coupon-1.0.0.wasm"), java.nio.file.StandardCopyOption.REPLACE_EXISTING)
        Files.copy(v2, wasmDir.resolve("coupon-1.0.1.wasm"), java.nio.file.StandardCopyOption.REPLACE_EXISTING)

        val sha = { p: Path ->
            val digest = java.security.MessageDigest.getInstance("SHA-256").digest(Files.readAllBytes(p))
            digest.joinToString("") { "%02x".format(it) }
        }
        Files.writeString(
            repo.resolve("catalog.json"),
            """
            [
              {"pluginId":"coupon","version":"1.0.0","business":"Coupon","policy":"AUTO_HOT_UPDATE",
               "file":"wasm/coupon-1.0.0.wasm","sha256":"${sha(wasmDir.resolve("coupon-1.0.0.wasm"))}"},
              {"pluginId":"coupon","version":"1.0.1","business":"Coupon","policy":"AUTO_HOT_UPDATE",
               "file":"wasm/coupon-1.0.1.wasm","sha256":"${sha(wasmDir.resolve("coupon-1.0.1.wasm"))}","isPatch":true},
              {"pluginId":"report","version":"2.1.0","business":"Report","policy":"ONE_TIME_IMPORT",
               "file":"wasm/coupon-1.0.0.wasm","sha256":"${sha(wasmDir.resolve("coupon-1.0.0.wasm"))}"}
            ]
            """.trimIndent(),
        )
        return repo
    }

    /** 启动 Python 参考服务端子进程。 */
    private fun startPythonServer(repo: Path, tmp: Path): PythonServer {
        val root = projectRoot()
        val script = root.resolve("clients/python/hot_engine_client/grpc_server.py")
        Assumptions.assumeTrue(Files.exists(script), "grpc_server.py missing")

        val port = findFreePort()
        val process = ProcessBuilder(
            "python3", script.toString(), "--repo", repo.toString(), "--port", port.toString(),
        )
            .redirectErrorStream(true)
            .redirectOutput(tmp.resolve("grpc-server.log").toFile())
            .start()
        return PythonServer(process, port)
    }

    private fun waitUntilAlive(port: Int, timeoutSec: Long) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(timeoutSec)
        while (System.nanoTime() < deadline) {
            try {
                ServerSocket(port).close()
                // 端口仍空闲 → 服务未就绪
            } catch (e: java.net.BindException) {
                // 被占用 → 服务已就绪
                return
            } catch (e: Exception) {
                // 其他异常继续等待
            }
            Thread.sleep(300)
        }
        throw IllegalStateException("python grpc server did not start on port $port")
    }

    private fun findFreePort(): Int = ServerSocket(0).use { it.localPort }

    private fun projectRoot(): Path {
        var dir = Path.of("").toAbsolutePath()
        repeat(6) {
            if (Files.isDirectory(dir.resolve("examples/wasm-plugin/artifacts"))) return dir
            dir = dir.parent ?: return@repeat
        }
        throw IllegalStateException("cannot locate project root")
    }

    private data class PythonServer(val process: Process, val port: Int)
}
