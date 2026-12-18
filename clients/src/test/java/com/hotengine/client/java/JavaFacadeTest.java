package com.hotengine.client.java;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.hotengine.client.errors.ErrorCode;
import com.hotengine.client.policy.UpdatePolicy;
import java.nio.charset.StandardCharsets;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * Java 门面全链路测试（企业级）：
 *
 * 验证 Java 消费端通过 {@link HotUpdateClientJava} 完成与 Kotlin 一致的
 * 业务语义：手动声明准入、AUTO 自动热更、一次性导入补丁热更、
 * MANUAL 手动闸门、清单 JSON 管理、完整性核查与卸载。
 */
@DisplayName("Java 门面（HotUpdateClientJava）")
class JavaFacadeTest {

    private static final byte[] V1 = "v1-wasm-bytes".getBytes(StandardCharsets.UTF_8);
    private static final byte[] V1P1 = "v1-wasm-bytes-patch".getBytes(StandardCharsets.UTF_8);
    private static final byte[] V2 = "v2-wasm-bytes".getBytes(StandardCharsets.UTF_8);

    private static JavaUpdateFeed.JavaAvailableUpdate update(
            String pluginId, String version, byte[] bytes) {
        return JavaUpdateFeed.JavaAvailableUpdate.builder(pluginId, version)
                .wasmBytes(bytes)
                .build();
    }

    @Test
    @DisplayName("declare：AUTO 插件声明成功进入引擎")
    void declareAuto(@TempDir Path tmp) {
        JavaFakeEnginePort engine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), engine)) {
            PluginEntryInfo entry = client.declare(
                    JavaDeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                            .wasmBytes(V1)
                            .version("1.0.0")
                            .business("Coupon")
                            .build());
            assertEquals("1.0.0", entry.getInstalledVersion());
            assertTrue(client.enginePort().contains("coupon"));
            assertNotNull(client.entry("coupon"));
        }
    }

    @Test
    @DisplayName("declare：重复声明被拒绝（Java 异常包装）")
    void declareDuplicate(@TempDir Path tmp) {
        JavaFakeEnginePort engine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), engine)) {
            JavaDeclarationRequest request = JavaDeclarationRequest.builder(
                            "coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                    .wasmBytes(V1)
                    .version("1.0.0")
                    .business("Coupon")
                    .build();
            client.declare(request);
            HotUpdateClientJavaException e = assertThrows(
                    HotUpdateClientJavaException.class, () -> client.declare(request));
            assertEquals(ErrorCode.PLUGIN_EXISTS.name(), e.getCode());
        }
    }

    @Test
    @DisplayName("sync：AUTO 自动热更；未声明插件跳过并提示手动声明")
    void syncAppliesAndSkipsUndeclared(@TempDir Path tmp) {
        JavaFakeEnginePort engine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), engine)) {
            client.declare(
                    JavaDeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                            .wasmBytes(V1).version("1.0.0").business("Coupon").build());

            JsonFileUpdateFeed feed = new JsonFileUpdateFeed(writeFeed(tmp, List.of(
                    update("coupon", "1.0.1", V1P1),
                    update("ghost", "9.9.9", V2))));
            SyncReportInfo report = client.sync(feed);

            assertEquals(1, report.getApplied().size());
            assertEquals("1.0.1", report.getApplied().get(0).getVersion());
            assertEquals(1, report.getSkipped().size());
            assertTrue(report.getSkipped().get(0).getDetail().contains("manual declaration"));
            assertTrue(client.enginePort().contains("coupon"));
            assertFalse(client.enginePort().contains("ghost"));
            assertTrue(engine.versionPath("coupon").contains("1.0.1"));
        }
    }

    @Test
    @DisplayName("sync：ONE_TIME_IMPORT 仅补丁自动；MINOR/MAJOR 跳过")
    void syncOneTimeImportPatchOnly(@TempDir Path tmp) {
        JavaFakeEnginePort engine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), engine)) {
            client.declare(
                    JavaDeclarationRequest.builder("oneoff", UpdatePolicy.ONE_TIME_IMPORT)
                            .wasmBytes(V1).version("1.0.0").business("Coupon")
                            .patchHotUpdate(true).build());

            SyncReportInfo report = client.sync(new InMemoryFeed(
                    update("oneoff", "1.0.1", V1P1),
                    update("oneoff", "1.1.0", V2)));
            assertEquals(1, report.getApplied().size());
            assertEquals("1.0.1", report.getApplied().get(0).getVersion());
            assertEquals(1, report.getSkipped().size());
            assertTrue(engine.versionPath("oneoff").contains("1.0.1"));
        }
    }

    @Test
    @DisplayName("applyPatch：MINOR 变化被拒绝并提示 declareUpdate")
    void applyPatchRejectsMinor(@TempDir Path tmp) {
        JavaFakeEnginePort engine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), engine)) {
            client.declare(
                    JavaDeclarationRequest.builder("oneoff", UpdatePolicy.ONE_TIME_IMPORT)
                            .wasmBytes(V1).version("1.0.0").business("Coupon").build());
            // PATCH 放行
            client.applyPatchBytes("oneoff", V1P1, "1.0.2", null, null);
            assertTrue(engine.versionPath("oneoff").contains("1.0.2"));
            // MINOR 拒绝
            HotUpdateClientJavaException e = assertThrows(
                    HotUpdateClientJavaException.class,
                    () -> client.applyPatchBytes("oneoff", V2, "1.1.0", null, null));
            assertTrue(e.getMessage().contains("declareUpdate"));
        }
    }

    @Test
    @DisplayName("declareUpdate：MANUAL 插件手动更新成功")
    void declareUpdateManual(@TempDir Path tmp) throws IOException {
        JavaFakeEnginePort engine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), engine)) {
            client.declare(
                    JavaDeclarationRequest.builder("gate", UpdatePolicy.MANUAL)
                            .wasmBytes(V1).version("1.0.0").business("Coupon").build());
            PluginEntryInfo entry = client.declareUpdate(
                    JavaUpdateRequest.builder("gate")
                            .wasmBytes(V2).toVersion("2.0.0").business("Coupon"));
            assertEquals("2.0.0", entry.getInstalledVersion());
            assertTrue(engine.versionPath("gate").contains("2.0.0"));
        }
    }

    @Test
    @DisplayName("boot：重启恢复 + verifyIntegrity + uninstall")
    void lifecycleEndToEnd(@TempDir Path tmp) throws IOException {
        JavaFakeEnginePort firstEngine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), firstEngine)) {
            client.declare(
                    JavaDeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
                            .wasmBytes(V1).version("1.0.0").business("Coupon").build());
        }
        // 重启：新引擎 + boot 恢复
        JavaFakeEnginePort freshEngine = new JavaFakeEnginePort();
        try (HotUpdateClientJava client = HotUpdateClientJava.create(
                tmp.resolve("m.json"), tmp.resolve("store"), freshEngine)) {
            BootReportInfo boot = client.boot();
            assertEquals(1, boot.getRestoredCount());
            assertTrue(freshEngine.contains("coupon"));

            // 篡改工件 → 完整性核查上报
            String artifact = client.entry("coupon").getInstalledPath();
            Files.writeString(tmp.resolve("store").resolve(artifact), "tampered!!!");
            List<IntegrityIssueInfo> issues = client.verifyIntegrity();
            assertFalse(issues.isEmpty());
            assertEquals("coupon", issues.get(0).getPluginId());

            // 卸载
            client.uninstall("coupon", true);
            assertNull(client.entry("coupon"));
            assertFalse(freshEngine.contains("coupon"));
        }
    }

    // --------------------------------------------------
    // 辅助
    // --------------------------------------------------

    /** 内存 feed（Java 直接构造）。 */
    private static final class InMemoryFeed implements JavaUpdateFeed {
        private final List<JavaUpdateFeed.JavaAvailableUpdate> updates;

        InMemoryFeed(JavaUpdateFeed.JavaAvailableUpdate... updates) {
            this.updates = List.of(updates);
        }

        @Override
        public List<JavaUpdateFeed.JavaAvailableUpdate> fetchUpdates() {
            return updates;
        }
    }

    /** 写一个 JSON feed 文件（临时调试传输格式）。 */
    private static Path writeFeed(Path tmp, List<JavaUpdateFeed.JavaAvailableUpdate> updates) {
        StringBuilder json = new StringBuilder("{\"updates\":[");
        for (int i = 0; i < updates.size(); i++) {
            JavaUpdateFeed.JavaAvailableUpdate u = updates.get(i);
            if (i > 0) {
                json.append(',');
            }
            String base64 = u.getWasmBytes() == null
                    ? "" : java.util.Base64.getEncoder().encodeToString(u.getWasmBytes());
            json.append("{\"pluginId\":\"").append(u.getPluginId())
                    .append("\",\"version\":\"").append(u.getVersion())
                    .append("\",\"wasmBytesBase64\":\"").append(base64)
                    .append("\"}");
        }
        json.append("]}");
        Path file = tmp.resolve("feed.json");
        try {
            Files.writeString(file, json.toString());
        } catch (java.io.IOException e) {
            throw new RuntimeException(e);
        }
        return file;
    }
}
