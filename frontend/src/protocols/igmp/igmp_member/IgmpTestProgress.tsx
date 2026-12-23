import { useEffect, useState } from "react";
import { igmpPlannedCounts, isIgmpConfig } from "./igmp-config.ts";
import { igmpActualCount, ownIgmpProgress } from "./igmp-progress.ts";

const PHASES = {
  warmup: "暖机保守上界等待",
  "general-query": "General Query / 全部组",
  "group-query": "Group-specific / 仅首组",
  cleanup: "核对身份与清理",
  complete: "客户端完成阶段（仍须最终身份核对）",
  failed: "客户端失败阶段",
};

export type IgmpProgressRun = {
  id: string;
  method: string;
  status: string;
  applied_config: unknown;
  progress?: unknown;
  report?: { summary?: unknown } | null;
};

export default function IgmpTestProgress({ run }: { run: IgmpProgressRun }) {
  const config = isIgmpConfig(run.applied_config) ? run.applied_config : null;
  const planned = config
    ? igmpPlannedCounts(run.method, config.groups.length)
    : null;
  const p = config
    ? ownIgmpProgress(run.progress, run.id, config.groups)
    : null;
  const key = p ? `${run.id}:${p.sequence}` : "";
  const [sample, setSample] = useState<{ key: string; at: number } | null>(
    null,
  );
  const [now, setNow] = useState(() => performance.now());

  useEffect(() => {
    setSample(key ? { key, at: performance.now() } : null);
    setNow(performance.now());
  }, [key]);

  useEffect(() => {
    if (run.status !== "running") return;
    const timer = window.setInterval(() => setNow(performance.now()), 1000);
    return () => window.clearInterval(timer);
  }, [run.id, run.status]);

  const age = sample?.key === key ? Math.max(0, now - sample.at) : 0;
  const remaining = p?.remaining_ms ?? null;
  const warmup = p?.warmup_remaining_upper_ms ?? null;

  return (
    <div className="igmp-progress-box" aria-label="IGMP 查询进度与实际计数">
      {p ? (
        <>
          <strong>当前阶段：{PHASES[p.phase]}</strong>
          <p>
            轮次：{p.round ?? "—"} · 进度序号 #{p.sequence}
            {run.status === "running"
              ? ` · 样本距今 ${(age / 1000).toFixed(1)} 秒`
              : " · 最终进度样本"}
          </p>
          <p>
            已发实际 Query：{p.queries_sent} · 已匹配原生 Report：
            {p.reports_matched} · 查询前观察到的候选 Report：
            {p.prequery_reports}
          </p>
          <p>
            本轮已覆盖组：{p.groups_covered.length}/{p.groups_expected.length}
            （已覆盖：{p.groups_covered.join(", ") || "无"}；期望：
            {p.groups_expected.join(", ") || "无"}）
          </p>
          {run.status === "running" && (
            <>
              <p>
                客户端剩余总预算：
                {remaining !== null && remaining > 0
                  ? `${(remaining / 1000).toFixed(1)} 秒`
                  : "0.0 秒"}
                · 已耗时 {(p.elapsed_ms / 1000).toFixed(1)} 秒
              </p>
              {p.phase === "warmup" && (
                <p>
                  剩余保守暖机上界：
                  {warmup !== null && warmup > 0
                    ? `${(warmup / 1000).toFixed(1)} 秒`
                    : "0.0 秒"}
                </p>
              )}
              {age > 5000 && (
                <p className="field-help">
                  已超过 5 秒未收到新进度行，可能正在等待本轮 12 秒查询窗口或执行最终身份核对。
                </p>
              )}
            </>
          )}
        </>
      ) : run.status === "running" ? (
        <p>
          {run.progress
            ? "收到不符合当前测试身份或组范围的进度记录，已忽略。"
            : "等待查询端上报首个有界进度样本…"}
        </p>
      ) : null}

      {run.report && (
        <>
          <strong>最终报告实际统计</strong>
          <p>
            检查组：{igmpActualCount(run.report.summary, "total") ?? "—"} · 实际
            Query：{igmpActualCount(run.report.summary, "actual_queries") ?? "—"} ·
            匹配原生 Report：
            {igmpActualCount(run.report.summary, "actual_reports") ?? "—"} ·
            查询前候选 Report：
            {igmpActualCount(run.report.summary, "prequery_reports") ?? "—"}
          </p>
        </>
      )}

      {planned && (
        <p className="field-help">
          计划口径：{planned.checks} 个检查组 · {planned.queries} 次实际 Query ·
          期望 {planned.reports} 条匹配 IGMPv2 Report（多组场景下检查组、Query 与 Report 数量分离计数）。
        </p>
      )}
    </div>
  );
}
