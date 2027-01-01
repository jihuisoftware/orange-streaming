// The native job may fail before the desktop writes a report. Publish only
// fixed stage names and bounded numeric counters in GitHub annotations.
const reasons = new Map([
    ["没有收到连续的预览音频","preview start"],
    ["未观察到预览缓冲区丢弃旧数据","preview stall"],
    ["清空后仍有旧音频","preview flush"],
    ["节目端未收到测试音频","programme start"],
    ["重新接入时采集实例已改变","preview rejoin"],
    ["节目采集实例在自检期间发生变化","source change"],
    ["节目音频切换未通过","routing switch"],
    ["节目采样点不连续","sample sequence"],
    ["节目混音、录制或监听路由异常","mixer routing"],
    ["节目退出后预览未能继续采集","preview continuation"],
    ["共享音频未按时释放","capture release"],
]);
const stages=new Set(["launch","report","programme","routing","clock","preview","overwrite","package"]);
const count = n => Number.isSafeInteger(n) && n >= 0 && n <= 999999999 ? n : null;

export function audioSample(round, report) {
    const result={round:count(round)};
    for (const key of ["verified_samples","gaps","dropped","split_packets","prefix_samples","space_waits","space_timeouts",
        "max_space_wait_us","timeout_dropped","first_queued_ms","min_queued_ms","max_queued_ms",
        "max_delivery_gap_us","max_read_gap_us","max_late_us"]) {
        result[key]=count(report?.programme?.[key]);
    }
    return result;
}

export function audioFailure(round, stage, report) {
    const r=audioSample(round,report);
    let reason=stages.has(stage)?stage:"check";
    if (stage==="programme") {
        if (r.gaps>0) reason="programme gap";
        else if (r.timeout_dropped>0) reason="reader timeout";
        else if (r.dropped>0) reason="programme overflow";
        else reason=reasons.get(report?.error) ?? reason;
    }
    const prefix="::error title=Shared audio continuity::";
    if (r.verified_samples===null) return prefix+`round ${r.round} / ${reason}, no programme counters`;
    const v=n=>n??"?";
    return prefix+`round ${r.round} / ${reason}, checked ${r.verified_samples}/96000, gaps ${v(r.gaps)}, dropped ${v(r.dropped)}, `+
        `queue first/min/max ${v(r.first_queued_ms)}/${v(r.min_queued_ms)}/${v(r.max_queued_ms)} ms, `+
        `waits ${v(r.space_waits)}, timeouts ${v(r.space_timeouts)}, timeout loss ${v(r.timeout_dropped)}, `+
        `split packets ${v(r.split_packets)}, prefix samples ${v(r.prefix_samples)}, `+
        `max wait ${v(r.max_space_wait_us)} us, max read gap ${v(r.max_read_gap_us)} us, `+
        `max delivery gap ${v(r.max_delivery_gap_us)} us, max late ${v(r.max_late_us)} us`;
}
