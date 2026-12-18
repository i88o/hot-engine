package com.hotengine.client.java;

import com.hotengine.client.errors.ErrorCode;
import com.hotengine.client.errors.FeedException;
import hotengine.v1.HotUpdate;
import hotengine.v1.HotUpdateServiceGrpc;
import io.grpc.ManagedChannel;
import io.grpc.ManagedChannelBuilder;
import java.io.ByteArrayOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;

/**
 * gRPC 更新订阅源（Java 侧 / 生产环境）。
 *
 * 对接 protos/hot_update.proto 的 HotUpdateService：
 * <ol>
 *   <li>{@code CheckUpdates} 拉取可用更新列表；</li>
 *   <li>没有直链（sourceUri）的条目用 {@code DownloadPlugin} 分块下载工件
 *       并做 SHA-256 校验，落盘到 {@code downloadDir}；</li>
 *   <li>生成的桩代码位于 clients/generated/java（protoc 生成）。</li>
 * </ol>
 *
 * <p>临时调试请用 {@link JsonFileUpdateFeed}（普通 JSON）。</p>
 */
public final class GrpcUpdateFeed implements JavaUpdateFeed, AutoCloseable {

    private final ManagedChannel channel;
    private final HotUpdateServiceGrpc.HotUpdateServiceBlockingStub stub;
    private final String clientId;
    private final Path downloadDir;

    /**
     * @param target gRPC 服务地址，如 {@code 127.0.0.1:50051}
     * @param clientId 客户端标识（审计）
     * @param downloadDir 分块下载工件的落盘目录
     */
    public GrpcUpdateFeed(String target, String clientId, Path downloadDir) {
        this.clientId = clientId == null ? "java-client" : clientId;
        this.downloadDir = downloadDir;
        this.channel = ManagedChannelBuilder.forTarget(target)
                .usePlaintext()
                .maxInboundMessageSize(32 * 1024 * 1024)
                .build();
        this.stub = HotUpdateServiceGrpc.newBlockingStub(channel);
    }

    @Override
    public List<JavaUpdateFeed.JavaAvailableUpdate> fetchUpdates() {
        HotUpdate.CheckUpdatesRequest request = HotUpdate.CheckUpdatesRequest.newBuilder()
                .setClientId(clientId)
                .build();
        HotUpdate.CheckUpdatesResponse response;
        try {
            response = stub.withDeadlineAfter(10, TimeUnit.SECONDS).checkUpdates(request);
        } catch (Exception e) {
            throw new FeedException("CheckUpdates failed: " + e.getMessage(), e);
        }

        List<JavaUpdateFeed.JavaAvailableUpdate> out = new ArrayList<>();
        for (HotUpdate.AvailableUpdate item : response.getUpdatesList()) {
            String sourceUri = item.getSourceUri().isEmpty() ? null : item.getSourceUri();
            byte[] bytes = null;

            if (sourceUri == null && downloadDir != null) {
                DownloadResult result = download(item.getPluginId(), item.getVersion(), item.getSha256());
                sourceUri = result.path.toString();
                bytes = result.data;
            }

            out.add(JavaUpdateFeed.JavaAvailableUpdate.builder(item.getPluginId(), item.getVersion())
                    .sourceUri(sourceUri)
                    .wasmBytes(bytes)
                    .sha256(item.getSha256().isEmpty() ? null : item.getSha256())
                    .isPatch(item.getChangeKind() == HotUpdate.ChangeKind.CHANGE_KIND_PATCH
                            ? Boolean.TRUE : null)
                    .build());
        }
        return out;
    }

    /** 分块下载结果（JDK 11 兼容，不使用 record）。 */
    private static final class DownloadResult {
        final Path path;
        final byte[] data;

        DownloadResult(Path path, byte[] data) {
            this.path = path;
            this.data = data;
        }
    }

    /** 分块下载工件并校验 SHA-256。 */
    private DownloadResult download(String pluginId, String version, String expectedSha256) {
        try {
            Files.createDirectories(downloadDir);
            HotUpdate.DownloadPluginRequest request = HotUpdate.DownloadPluginRequest.newBuilder()
                    .setPluginId(pluginId)
                    .setVersion(version)
                    .build();

            ByteArrayOutputStream buffer = new ByteArrayOutputStream();
            String sha256 = expectedSha256 == null ? "" : expectedSha256;
            java.util.Iterator<HotUpdate.PluginChunk> chunks = stub.downloadPlugin(request);
            while (chunks.hasNext()) {
                HotUpdate.PluginChunk chunk = chunks.next();
                if (!chunk.getSha256().isEmpty()) {
                    sha256 = chunk.getSha256();
                }
                buffer.writeBytes(chunk.getData().toByteArray());
            }

            byte[] data = buffer.toByteArray();
            if (!sha256.isEmpty()) {
                String actual = toHex(
                        MessageDigest.getInstance("SHA-256").digest(data));
                if (!actual.equalsIgnoreCase(sha256)) {
                    throw new FeedException("downloaded artifact sha256 mismatch for " + pluginId + "@" + version
                            + ": expected=" + sha256 + " actual=" + actual);
                }
            }
            Path target = downloadDir.resolve(pluginId + "-" + version + ".wasm");
            Files.write(target, data);
            return new DownloadResult(target, data);
        } catch (FeedException e) {
            throw e;
        } catch (Exception e) {
            throw new FeedException("DownloadPlugin " + pluginId + "@" + version + " failed: " + e.getMessage(), e);
        }
    }

    /** JDK 11 无 HexFormat，手写十六进制转换。 */
    private static String toHex(byte[] bytes) {
        StringBuilder sb = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) {
            sb.append(Character.forDigit((b >> 4) & 0xF, 16));
            sb.append(Character.forDigit(b & 0xF, 16));
        }
        return sb.toString();
    }

    /** GetManifest：返回原始 protobuf 清单（诊断用）。 */
    public HotUpdate.PluginManifest getManifestRaw() {
        HotUpdate.GetManifestRequest request = HotUpdate.GetManifestRequest.newBuilder()
                .setClientId(clientId)
                .build();
        try {
            return stub.withDeadlineAfter(10, TimeUnit.SECONDS).getManifest(request).getManifest();
        } catch (Exception e) {
            throw new FeedException("GetManifest failed: " + e.getMessage(), e);
        }
    }

    /** ReportStatus：上报 sync 结果（pluginId -> [version, status, reason]）。 */
    public boolean reportStatus(List<String[]> outcomes) {
        HotUpdate.ReportStatusRequest.Builder builder = HotUpdate.ReportStatusRequest.newBuilder()
                .setClientId(clientId);
        for (String[] outcome : outcomes) {
            builder.addOutcomes(HotUpdate.SyncOutcome.newBuilder()
                    .setPluginId(outcome[0])
                    .setVersion(outcome[1])
                    .setStatus(outcome[2])
                    .setReason(outcome.length > 3 ? outcome[3] : "")
                    .build());
        }
        try {
            return stub.withDeadlineAfter(10, TimeUnit.SECONDS).reportStatus(builder.build()).getAccepted();
        } catch (Exception e) {
            throw new FeedException("ReportStatus failed: " + e.getMessage(), e);
        }
    }

    @Override
    public void close() {
        channel.shutdown();
        try {
            channel.awaitTermination(2, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }
}
