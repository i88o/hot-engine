package com.hotengine.client.java;

/** Wasm 体检报告（Java 视图）：业务识别结果。 */
public final class InspectionReportInfo {

    private final String business;
    private final String version;
    private final boolean healthOk;
    private final long sizeBytes;
    private final String sha256;

    InspectionReportInfo(com.hotengine.client.core.InspectionReport r) {
        this.business = r.getBusiness();
        this.version = r.getVersion();
        this.healthOk = r.getHealthOk();
        this.sizeBytes = r.getSizeBytes();
        this.sha256 = r.getSha256();
    }

    /** 业务标识（如 "Coupon"）；插件未导出 BusinessDescription 时为 null。 */
    public String getBusiness() { return business; }

    /** 插件自述版本（version 函数返回值）。 */
    public String getVersion() { return version; }

    /** health_check 是否通过。 */
    public boolean isHealthOk() { return healthOk; }

    /** Wasm 字节数。 */
    public long getSizeBytes() { return sizeBytes; }

    /** SHA-256。 */
    public String getSha256() { return sha256; }

    @Override
    public String toString() {
        return "InspectionReportInfo(business=" + business + ", version=" + version
                + ", healthOk=" + healthOk + ")";
    }
}
