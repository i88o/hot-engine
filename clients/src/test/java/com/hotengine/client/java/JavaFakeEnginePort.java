package com.hotengine.client.java;

import com.hotengine.client.errors.EngineOperationException;
import com.hotengine.client.errors.ErrorCode;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Java 侧内存版引擎端口（单测用）。
 *
 * 与 Kotlin 的 FakeEnginePort 语义一致，并支持 Java 断言：
 * - {@code businessDescription}：BusinessDescription 的模拟返回（默认 Coupon）；
 * - {@code selfVersion}：version 函数的模拟返回；
 * - {@code failNextReloadWith}：下一次 reload 抛异常（模拟坏包）。
 */
public final class JavaFakeEnginePort implements com.hotengine.client.engine.HotEnginePort {

    private final Map<String, String> versions = new ConcurrentHashMap<>();
    private final Map<String, Boolean> loaded = new ConcurrentHashMap<>();

    /** 插件自述业务（BusinessDescription 的模拟返回）。 */
    public volatile String businessDescription = "Coupon";

    /** 插件自述版本（version 函数的模拟返回）。 */
    public volatile String selfVersion = "1.0.0";

    /** 下一次 reload 注入的异常（用后即清）。 */
    public volatile RuntimeException failNextReloadWith;

    @Override
    public void loadPlugin(String pluginId, String wasmPath) {
        versions.put(pluginId, wasmPath);
        loaded.put(pluginId, Boolean.TRUE);
    }

    @Override
    public void reloadPlugin(
            String pluginId, String wasmPath, String healthCheckFunction, byte[] healthCheckInput) {
        RuntimeException injected = failNextReloadWith;
        if (injected != null) {
            failNextReloadWith = null;
            throw injected;
        }
        versions.put(pluginId, wasmPath);
        loaded.put(pluginId, Boolean.TRUE);
    }

    @Override
    public byte[] call(String pluginId, String function, byte[] input) {
        if (!contains(pluginId)) {
            throw new EngineOperationException("not loaded: " + pluginId, ErrorCode.PLUGIN_NOT_FOUND);
        }
        switch (function) {
            case "BusinessDescription":
                return businessDescription.getBytes(StandardCharsets.UTF_8);
            case "version":
                return selfVersion.getBytes(StandardCharsets.UTF_8);
            case "health_check":
                return "ok".getBytes(StandardCharsets.UTF_8);
            default:
                return function.getBytes(StandardCharsets.UTF_8);
        }
    }

    @Override
    public void unloadPlugin(String pluginId) {
        loaded.remove(pluginId);
        versions.remove(pluginId);
    }

    @Override
    public boolean contains(String pluginId) {
        return Boolean.TRUE.equals(loaded.get(pluginId));
    }

    @Override
    public int pluginCount() {
        return loaded.size();
    }

    @Override
    public void close() {
        loaded.clear();
        versions.clear();
    }

    /** 当前记录的工件路径（断言用）。 */
    public String versionPath(String pluginId) {
        return versions.get(pluginId);
    }
}
