package com.hotengine.client.java;

/** 完整性核查问题（Java 视图）。 */
public final class IntegrityIssueInfo {

    private final String pluginId;
    private final String kind;
    private final String detail;

    IntegrityIssueInfo(com.hotengine.client.core.IntegrityIssue i) {
        this.pluginId = i.getPluginId();
        this.kind = i.getKind();
        this.detail = i.getDetail();
    }

    public String getPluginId() { return pluginId; }

    /** 问题类型：FILE_MISSING / CHECKSUM_DRIFT / ENGINE_MISSING / VERSION_MISMATCH。 */
    public String getKind() { return kind; }

    public String getDetail() { return detail; }

    @Override
    public String toString() {
        return "IntegrityIssueInfo(" + pluginId + "/" + kind + ": " + detail + ")";
    }
}
