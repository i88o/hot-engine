package com.hotengine.client.java;

/**
 * 插件条目信息（Java 视图）。
 *
 * 对应清单 JSON 中的单个插件对象；字段与 Kotlin {@code PluginEntry} 一致。
 * 所有方法都是普通 getter，Java 调用无 Kotlin 语法负担。
 */
public final class PluginEntryInfo {

    private final String id;
    private final String business;
    private final String version;
    private final String installedVersion;
    private final String updatePolicy;
    private final boolean patchHotUpdate;
    private final String installedPath;
    private final String installedSha256;
    private final String sourceUri;
    private final String declaredAt;
    private final String updatedAt;

    PluginEntryInfo(
            String id,
            String business,
            String version,
            String installedVersion,
            String updatePolicy,
            boolean patchHotUpdate,
            String installedPath,
            String installedSha256,
            String sourceUri,
            String declaredAt,
            String updatedAt) {
        this.id = id;
        this.business = business;
        this.version = version;
        this.installedVersion = installedVersion;
        this.updatePolicy = updatePolicy;
        this.patchHotUpdate = patchHotUpdate;
        this.installedPath = installedPath;
        this.installedSha256 = installedSha256;
        this.sourceUri = sourceUri;
        this.declaredAt = declaredAt;
        this.updatedAt = updatedAt;
    }

    /** 插件唯一 ID。 */
    public String getId() { return id; }

    /** 业务标识（来自插件 BusinessDescription，如 "Coupon"）；可能为 null。 */
    public String getBusiness() { return business; }

    /** 清单声明的当前版本。 */
    public String getVersion() { return version; }

    /** 引擎实际热更到的版本。 */
    public String getInstalledVersion() { return installedVersion; }

    /** 更新策略：AUTO_HOT_UPDATE / ONE_TIME_IMPORT / MANUAL。 */
    public String getUpdatePolicy() { return updatePolicy; }

    /** 一次性导入策略下是否允许自动热更修复补丁。 */
    public boolean isPatchHotUpdate() { return patchHotUpdate; }

    /** 已安装工件相对仓库根的路径。 */
    public String getInstalledPath() { return installedPath; }

    /** 已安装工件的 SHA-256。 */
    public String getInstalledSha256() { return installedSha256; }

    /** 来源 URI（审计字段）。 */
    public String getSourceUri() { return sourceUri; }

    /** 首次声明时间（ISO-8601 UTC）。 */
    public String getDeclaredAt() { return declaredAt; }

    /** 最近更新时间（ISO-8601 UTC）。 */
    public String getUpdatedAt() { return updatedAt; }

    @Override
    public String toString() {
        return "PluginEntryInfo{id=" + id + ", business=" + business + ", version=" + version
                + ", installed=" + installedVersion + ", policy=" + updatePolicy
                + ", patchHotUpdate=" + patchHotUpdate + "}";
    }

    /** 由 Kotlin 条目转换，包内可见。 */
    static PluginEntryInfo of(com.hotengine.client.manifest.PluginEntry e) {
        return new PluginEntryInfo(
                e.getId(),
                e.getBusiness(),
                e.getVersion(),
                e.getInstalledVersion(),
                e.getUpdatePolicy().getWireName(),
                e.getPatchHotUpdate(),
                e.getInstalledPath(),
                e.getInstalledSha256(),
                e.getSourceUri(),
                e.getDeclaredAt(),
                e.getUpdatedAt());
    }
}
