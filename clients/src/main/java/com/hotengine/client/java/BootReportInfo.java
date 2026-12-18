package com.hotengine.client.java;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/** 启动恢复报告（Java 视图）。 */
public final class BootReportInfo {

    private final int restoredCount;
    private final List<String> alreadyLoaded;
    private final List<String> restoreFailures;

    BootReportInfo(com.hotengine.client.core.BootReport r) {
        this.restoredCount = r.getRestoredCount();
        this.alreadyLoaded =
                Collections.unmodifiableList(new ArrayList<>(r.getAlreadyLoaded()));
        ArrayList<String> failures = new ArrayList<>();
        for (com.hotengine.client.core.RestoreFailure f : r.getRestoreFailures()) {
            failures.add(f.getPluginId() + ": " + f.getError());
        }
        this.restoreFailures = Collections.unmodifiableList(failures);
    }

    /** 本次启动重新加载进引擎的插件数。 */
    public int getRestoredCount() { return restoredCount; }

    /** 引擎中本来就在的插件 ID。 */
    public List<String> getAlreadyLoaded() { return alreadyLoaded; }

    /** 恢复失败详情（pluginId: reason）。 */
    public List<String> getRestoreFailures() { return restoreFailures; }

    @Override
    public String toString() {
        return "BootReportInfo(restored=" + restoredCount + ", already=" + alreadyLoaded.size()
                + ", failures=" + restoreFailures.size() + ")";
    }
}
