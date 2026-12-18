package com.hotengine.client.java;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Hot Engine 消费端 Java 门面。
 *
 * Java 侧唯一入口：内部委托 Kotlin 核心（{@code HotUpdateClient}），
 * 引擎通道遵循「UniFFI 优先、C ABI 兜底」（见 EnginePortProvider）。
 *
 * 核心语义：
 * <ul>
 *   <li>注册过（AUTO_HOT_UPDATE）的插件：sync(feed) 自动热更新；</li>
 *   <li>未注册的插件：任何更新都会被拒绝，必须先手动声明；</li>
 *   <li>一次性导入（ONE_TIME_IMPORT）：不参与自动更新，
 *       但修复补丁默认仍自动热更；非补丁更新必须 declareUpdate；</li>
 *   <li>MANUAL：一切更新都必须手动声明。</li>
 * </ul>
 *
 * Java 使用示例：
 * <pre>{@code
 * try (HotUpdateClientJava client = HotUpdateClientJava.create(
 *         Path.of("data/hot-plugins.json"), Path.of("data/store"), "target/release")) {
 *     client.boot();
 *
 *     // 注册：自动热更新
 *     client.declare(JavaDeclarationRequest.builder("coupon", UpdatePolicy.AUTO_HOT_UPDATE)
 *             .wasmSource(Path.of("wasm/coupon-1.0.0.wasm"))
 *             .business("Coupon")
 *             .build());
 *
 *     // 一次性导入：只有补丁会自动热更
 *     client.declare(JavaDeclarationRequest.builder("legacy-report", UpdatePolicy.ONE_TIME_IMPORT)
 *             .wasmSource(Path.of("wasm/report-2.1.0.wasm"))
 *             .business("Report")
 *             .patchHotUpdate(true)
 *             .build());
 *
 *     // 修复补丁：一次性导入插件也能热更
 *     client.applyPatch("legacy-report", Path.of("wasm/report-2.1.1.wasm"), "2.1.1", null, null);
 *
 *     // 自动热更循环
 *     SyncReportInfo report = client.sync(myGrpcFeed);
 * }
 * }</pre>
 */
public final class HotUpdateClientJava implements AutoCloseable {

    private final com.hotengine.client.core.HotUpdateClient delegate;
    private final com.hotengine.client.engine.HotEnginePort enginePort;
    private final String engineChannel;

    private HotUpdateClientJava(
            com.hotengine.client.core.HotUpdateClient delegate,
            com.hotengine.client.engine.HotEnginePort enginePort,
            String engineChannel) {
        this.delegate = delegate;
        this.enginePort = enginePort;
        this.engineChannel = engineChannel;
    }

    // --------------------------------------------------
    // 创建
    // --------------------------------------------------

    /**
     * 创建客户端并自动选择引擎通道（UniFFI 优先，C ABI 兜底）。
     *
     * @param manifestFile 清单 JSON 路径（如 data/hot-plugins.json）
     * @param storeRoot 插件工件仓库根目录
     * @param jnaLibraryPath 原生库搜索路径（如 target/release）
     */
    public static HotUpdateClientJava create(Path manifestFile, Path storeRoot, String jnaLibraryPath) {
        com.hotengine.client.engine.EnginePortProvider provider =
                com.hotengine.client.engine.EnginePortProvider.INSTANCE;
        kotlin.Pair<com.hotengine.client.engine.HotEnginePort, String> pair =
                provider.createPreferred(jnaLibraryPath,
                        com.hotengine.client.engine.EnginePortProvider.Preference.UNIFFI_FIRST);
        return new HotUpdateClientJava(
                new com.hotengine.client.core.HotUpdateClient(manifestFile, storeRoot, pair.getFirst()),
                pair.getFirst(),
                pair.getSecond());
    }

    /**
     * 创建客户端并显式指定引擎端口（单测常用 FakeHotEnginePort）。
     */
    public static HotUpdateClientJava create(
            Path manifestFile, Path storeRoot, com.hotengine.client.engine.HotEnginePort engine) {
        return new HotUpdateClientJava(
                new com.hotengine.client.core.HotUpdateClient(manifestFile, storeRoot, engine),
                engine,
                "custom");
    }

    // --------------------------------------------------
    // 生命周期
    // --------------------------------------------------

    /** 启动：加载清单（含备份恢复）并把已安装插件恢复进引擎。 */
    public BootReportInfo boot() {
        return wrap(() -> new BootReportInfo(delegate.boot()));
    }

    // --------------------------------------------------
    // 手动声明（准入）
    // --------------------------------------------------

    /** 首次声明并安装插件（未注册插件的唯一准入入口）。 */
    public PluginEntryInfo declare(JavaDeclarationRequest request) {
        return wrap(() -> PluginEntryInfo.of(delegate.declare(request.toKotlin())));
    }

    /** 手动声明更新（ONE_TIME_IMPORT 非补丁更新 / MANUAL 一切更新的入口）。 */
    public PluginEntryInfo declareUpdate(JavaUpdateRequest.Builder request) {
        return wrap(() -> PluginEntryInfo.of(delegate.declareUpdate(request.build().toKotlin())));
    }

    /**
     * 修复补丁热更：一次性导入插件也支持。
     *
     * @param pluginId 已声明插件 ID
     * @param wasmSource 补丁 Wasm 路径
     * @param toVersion 目标版本；null 视为同版本 hotfix
     * @param expectedSha256 期望 SHA-256（可 null）
     * @param sourceUri 来源 URI（可 null）
     */
    public PluginEntryInfo applyPatch(
            String pluginId, Path wasmSource, String toVersion, String expectedSha256, String sourceUri) {
        return wrap(() -> PluginEntryInfo.of(
                delegate.applyPatch(pluginId, wasmSource, null, toVersion, expectedSha256, sourceUri)));
    }

    /** 字节版修复补丁热更。 */
    public PluginEntryInfo applyPatchBytes(
            String pluginId, byte[] wasmBytes, String toVersion, String expectedSha256, String sourceUri) {
        return wrap(() -> PluginEntryInfo.of(
                delegate.applyPatch(pluginId, null, wasmBytes, toVersion, expectedSha256, sourceUri)));
    }

    // --------------------------------------------------
    // 自动热更新
    // --------------------------------------------------

    /** 自动热更循环：按策略应用订阅源中的更新（未声明插件一律跳过并提示）。 */
    public SyncReportInfo sync(JavaUpdateFeed feed) {
        return wrap(() -> new SyncReportInfo(delegate.sync(JavaUpdateFeed.toKotlin(feed))));
    }

    // --------------------------------------------------
    // 体检 / 查询 / 维护
    // --------------------------------------------------

    /** 对任意 Wasm 做业务识别体检（不安装）。 */
    public InspectionReportInfo inspect(Path wasmSource) {
        return wrap(() -> new InspectionReportInfo(delegate.inspect(wasmSource, null)));
    }

    /** 字节版体检。 */
    public InspectionReportInfo inspectBytes(byte[] wasmBytes) {
        return wrap(() -> new InspectionReportInfo(delegate.inspect(null, wasmBytes)));
    }

    /** 查询插件条目；不存在返回 null。 */
    public PluginEntryInfo entry(String pluginId) {
        com.hotengine.client.manifest.PluginEntry e = delegate.entry(pluginId);
        return e == null ? null : PluginEntryInfo.of(e);
    }

    /** 全部条目快照。 */
    public List<PluginEntryInfo> entries() {
        List<PluginEntryInfo> out = new ArrayList<>();
        for (com.hotengine.client.manifest.PluginEntry e : delegate.entries()) {
            out.add(PluginEntryInfo.of(e));
        }
        return out;
    }

    /** 卸载插件（引擎 + 清单 + 可选文件清理）。 */
    public void uninstall(String pluginId, boolean deleteFiles) {
        wrap(() -> {
            delegate.uninstall(pluginId, deleteFiles);
            return null;
        });
    }

    /** 完整性核查。 */
    public List<IntegrityIssueInfo> verifyIntegrity() {
        return wrap(() -> {
            List<IntegrityIssueInfo> out = new ArrayList<>();
            for (com.hotengine.client.core.IntegrityIssue i : delegate.verifyIntegrity()) {
                out.add(new IntegrityIssueInfo(i));
            }
            return out;
        });
    }

    /** 实际使用的引擎通道名："uniffi" / "cabi" / "custom"。 */
    public String getEngineChannel() {
        return engineChannel;
    }

    /** 底层引擎端口（高级用途：直接调用插件函数）。 */
    public com.hotengine.client.engine.HotEnginePort enginePort() {
        return enginePort;
    }

    @Override
    public void close() {
        delegate.close();
    }

    // --------------------------------------------------
    // 内部
    // --------------------------------------------------

    private <T> T wrap(ThrowingSupplier<T> body) {
        try {
            return body.get();
        } catch (com.hotengine.client.errors.HotUpdateClientException e) {
            throw new HotUpdateClientJavaException(e);
        }
    }

    @FunctionalInterface
    private interface ThrowingSupplier<T> {
        T get() throws com.hotengine.client.errors.HotUpdateClientException;
    }
}
