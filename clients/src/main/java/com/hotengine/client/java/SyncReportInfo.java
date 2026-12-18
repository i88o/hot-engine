package com.hotengine.client.java;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/** 一次 sync（自动热更循环）的汇总报告（Java 视图）。 */
public final class SyncReportInfo {

    private final List<UpdateOutcomeInfo> applied;
    private final List<UpdateOutcomeInfo> skipped;
    private final List<UpdateOutcomeInfo> failed;

    SyncReportInfo(com.hotengine.client.core.SyncReport r) {
        this.applied = toList(r.getApplied());
        this.skipped = toList(r.getSkipped());
        this.failed = toList(r.getFailed());
    }

    private static List<UpdateOutcomeInfo> toList(List<com.hotengine.client.core.UpdateOutcome> list) {
        ArrayList<UpdateOutcomeInfo> out = new ArrayList<>();
        for (com.hotengine.client.core.UpdateOutcome o : list) {
            out.add(new UpdateOutcomeInfo(o));
        }
        return Collections.unmodifiableList(out);
    }

    /** 已自动应用的热更。 */
    public List<UpdateOutcomeInfo> getApplied() { return applied; }

    /** 被策略跳过（如未声明、非补丁版本）。 */
    public List<UpdateOutcomeInfo> getSkipped() { return skipped; }

    /** 尝试应用但失败（旧版本不受影响）。 */
    public List<UpdateOutcomeInfo> getFailed() { return failed; }

    @Override
    public String toString() {
        return "SyncReportInfo(applied=" + applied.size() + ", skipped=" + skipped.size()
                + ", failed=" + failed.size() + ")";
    }
}
