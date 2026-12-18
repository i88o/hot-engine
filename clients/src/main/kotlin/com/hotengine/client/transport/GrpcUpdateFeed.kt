package com.hotengine.client.transport

import com.hotengine.client.core.AvailableUpdate
import com.hotengine.client.core.UpdateFeed
import com.hotengine.client.errors.ErrorCode
import com.hotengine.client.errors.FeedException
import hotengine.v1.HotUpdate.CheckUpdatesRequest
import hotengine.v1.HotUpdate.DownloadPluginRequest
import hotengine.v1.HotUpdateServiceGrpc
import io.grpc.ManagedChannel
import io.grpc.ManagedChannelBuilder
import java.io.ByteArrayOutputStream
import java.nio.file.Files
import java.nio.file.Path
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

/**
 * gRPC 更新订阅源（Kotlin / 生产环境）。
 *
 * 对接 protos/hot_update.proto 的 HotUpdateService：
 * 1. [CheckUpdates] 获取可用更新列表；
 * 2. 对没有直链（sourceUri）的条目，用 [DownloadPlugin] 分块下载工件
 *    并做 SHA-256 校验，落盘到 [downloadDir]；
 * 3. 生成的桩代码（clients/generated/java）由 protoc 生成，Kotlin 直接使用。
 *
 * 临时调试请用 [JsonFileUpdateFeed]（普通 JSON）。
 *
 * @param target gRPC 服务地址，如 `127.0.0.1:50051`
 * @param clientId 客户端标识（审计）
 * @param downloadDir 分块下载工件的落盘目录
 */
class GrpcUpdateFeed(
    target: String,
    private val clientId: String = "kotlin-client",
    private val downloadDir: Path? = null,
    usePlaintext: Boolean = true,
) : UpdateFeed, AutoCloseable {

    private val channel: ManagedChannel =
        ManagedChannelBuilder.forTarget(target)
            .apply { if (usePlaintext) usePlaintext() }
            .maxInboundMessageSize(32 * 1024 * 1024)
            .build()

    private val stub = HotUpdateServiceGrpc.newBlockingStub(channel)

    /** 调用 CheckUpdates；返回原始响应（供测试断言）。 */
    fun checkUpdatesRaw(): hotengine.v1.HotUpdate.CheckUpdatesResponse {
        val request = CheckUpdatesRequest.newBuilder()
            .setClientId(clientId)
            .build()
        return try {
            stub.withDeadlineAfter(10, TimeUnit.SECONDS).checkUpdates(request)
        } catch (e: Exception) {
            throw FeedException("CheckUpdates failed: ${e.message}", cause = e)
        }
    }

    override fun availableUpdates(): List<AvailableUpdate> {
        val response = checkUpdatesRaw()
        return response.updatesList.map { item ->
            var sourceUri: String? = item.sourceUri.takeIf { it.isNotEmpty() }
            var bytes: ByteArray? = null

            if (sourceUri == null && downloadDir != null) {
                val (path, downloaded) = download(item.pluginId, item.version, item.sha256)
                sourceUri = path
                bytes = downloaded
            }

            AvailableUpdate(
                pluginId = item.pluginId,
                version = item.version,
                wasmSource = sourceUri?.let { Path.of(it) },
                wasmBytes = bytes,
                sourceUri = item.sourceUri.takeIf { it.isNotEmpty() },
                sha256 = item.sha256.takeIf { it.isNotEmpty() },
                isPatch = item.changeKind == hotengine.v1.HotUpdate.ChangeKind.CHANGE_KIND_PATCH,
            )
        }
    }

    /** 分块下载工件并校验 SHA-256。返回 (落盘路径, 期望字节)。 */
    private fun download(pluginId: String, version: String, expectedSha256: String): Pair<String, ByteArray> {
        val dir = requireNotNull(downloadDir) { "downloadDir is required for DownloadPlugin" }
        Files.createDirectories(dir)
        val target = dir.resolve("$pluginId-$version.wasm")

        val request = DownloadPluginRequest.newBuilder()
            .setPluginId(pluginId)
            .setVersion(version)
            .build()

        val buffer = ByteArrayOutputStream()
        var sha256 = expectedSha256
        try {
            stub.downloadPlugin(request).forEachRemaining { chunk ->
                if (chunk.sha256.isNotEmpty()) sha256 = chunk.sha256
                buffer.write(chunk.data.toByteArray())
            }
        } catch (e: Exception) {
            throw FeedException("DownloadPlugin $pluginId@$version failed: ${e.message}", cause = e)
        }

        val data = buffer.toByteArray()
        val actual = MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }
        if (sha256.isNotEmpty() && !actual.equals(sha256, ignoreCase = true)) {
            throw FeedException(
                "downloaded artifact sha256 mismatch for $pluginId@$version: expected=$sha256 actual=$actual",
            )
        }
        Files.write(target, data)
        return target.toString() to data
    }

    /** GetManifest：返回服务端清单 dict 形式（诊断用）。 */
    fun getManifestRaw(): hotengine.v1.HotUpdate.PluginManifest {
        val request = hotengine.v1.HotUpdate.GetManifestRequest.newBuilder()
            .setClientId(clientId)
            .build()
        return stub.withDeadlineAfter(10, TimeUnit.SECONDS).getManifest(request).manifest
    }

    /** ReportStatus：上报 sync 结果。 */
    fun reportStatus(outcomes: List<Pair<String, Pair<String, Pair<String, String>>>>): Boolean {
        val builder = hotengine.v1.HotUpdate.ReportStatusRequest.newBuilder()
            .setClientId(clientId)
        for ((pluginId, pair) in outcomes) {
            builder.addOutcomes(
                hotengine.v1.HotUpdate.SyncOutcome.newBuilder()
                    .setPluginId(pluginId)
                    .setVersion(pair.first)
                    .setStatus(pair.second.first)
                    .setReason(pair.second.second)
                    .build()
            )
        }
        return stub.withDeadlineAfter(10, TimeUnit.SECONDS).reportStatus(builder.build()).accepted
    }

    override fun close() {
        channel.shutdown()
        channel.awaitTermination(2, TimeUnit.SECONDS)
    }
}
