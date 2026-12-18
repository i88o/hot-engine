package com.hotengine.client.java;

/** 单条更新的处理结果（Java 视图）。 */
public final class UpdateOutcomeInfo {

    private final String pluginId;
    private final String version;
    private final String status; // APPLIED / SKIPPED / FAILED
    private final String detail;

    UpdateOutcomeInfo(com.hotengine.client.core.UpdateOutcome o) {
        this.pluginId = o.getPluginId();
        this.version = o.getVersion();
        this.status = o.getStatus().name();
        this.detail = o.getDetail();
    }

    public String getPluginId() { return pluginId; }

    public String getVersion() { return version; }

    public String getStatus() { return status; }

    public String getDetail() { return detail; }

    @Override
    public String toString() {
        return "UpdateOutcomeInfo(" + pluginId + " -> " + version + " " + status + ")";
    }
}
