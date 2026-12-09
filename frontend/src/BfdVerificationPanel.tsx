import { useRef } from "react";
import { bfdDescription, bfdModeLabels, type BfdConfig } from "./bfd-config";
import { bfdVerificationIsPrevious, bfdVerificationSummary, type BfdWorkspaceTarget } from "./bfd-workspace";
import { boundedWireSummary, ownProtocolTest, type ProtocolTestRun } from "./protocol-tests";
import useProtocolTests from "./useProtocolTests";

const phaseLabels: Record<string, string> = {
  real_bidirectional_up: "双向会话 Up",
  normal_valid_up_periods: "正常周期收发",
  client_initiated_poll_actual_target_final: "验证对端发起 Poll，A 端回送 Final",
  actual_target_poll: "收到 A 端发起的 Poll",
  target_poll_completed_after_actual_final: "A 端收到 Final 并完成 Poll",
  post_poll_valid_up_periods: "Poll 后会话保持 Up",
  target_fault_window_started: "观察到 A 端进入场景窗口",
  target_fault_window_complete_and_client_detection: "窗口结束，验证对端已检测超时",
  same_identity_normal_recovery: "原会话身份下双向恢复 Up",
  no_same_epoch_rearm: "恢复后同一会话未再次触发场景",
};

function Evidence({ title, value }: { title: string; value: Record<string, unknown> }) {
  const hasEvidence = Object.values(value).some((item) => item !== undefined);
  const preview = hasEvidence ? boundedWireSummary(value) : null;
  return (
    <div className="wire-summary">
      <h4>{title}</h4>
      {preview ? (
        <details>
          <summary>展开观测记录</summary>
          <pre className="protocol-wire">{preview.text}</pre>
          {preview.truncated && <p>页面预览已截断，可下载 JSON 查看保留的记录。</p>}
        </details>
      ) : <p className="muted">本轮未记录。</p>}
    </div>
  );
}

function VerificationResult({ run, instance, retained }: {
  run: ProtocolTestRun<BfdConfig>;
  instance: BfdWorkspaceTarget;
  retained: boolean;
}) {
  const { label, checks, errors, cleanup } = bfdVerificationSummary(run);
  const previous = (retained && run.status !== "running") || bfdVerificationIsPrevious(run, instance);
  function download() {
    const url = URL.createObjectURL(new Blob([JSON.stringify(run, null, 2) + "\n"], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `${instance.id}-test-${run.id}.json`;
    document.body.append(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  return (
    <div className="test-result">
      <div className="test-result-heading">
        <div role="status">
          {previous && <strong>上次验证</strong>}
          <span className={`test-status test-status-${run.status}`}>{label}</span>
          {run.status !== "running" && <span>已返回 {checks.length} / 2 轮</span>}
          {typeof run.report?.seconds === "number" && <span>{run.report.seconds.toFixed(2)} 秒</span>}
        </div>
        <button className="button" type="button" onClick={download} disabled={run.status === "running"}>下载 JSON 报告</button>
      </div>
      <div className="test-snapshot">
        <span>{bfdDescription(run.applied_config)}</span>
        <span>验证 ID <code>{run.id}</code></span>
        <span>A 端容器 <code title={run.source_container_id}>{run.source_container_id.slice(0, 12)}</code></span>
      </div>
      <div className={`test-cleanup ${run.cleanup_complete ? "complete" : run.status === "running" ? "pending" : "residue"}`}>{cleanup}</div>
      {errors.map((error) => <p className="test-error" key={error} role="alert">{error}</p>)}
      <div className="test-check-list">
        {checks.map((check, index) => {
          const evidence = check.response;
          const release = evidence?.release as { own_epoch_observed_down?: boolean } | undefined;
          return (
            <details className={`test-check ${check.passed ? "passed" : "failed"}`} key={`${index}-${check.name}`} open={!check.passed}>
              <summary>
                <span className="test-check-name">第 {index + 1} 轮</span>
                <span className="test-check-outcome">{check.passed ? "通过" : "失败"}</span>
              </summary>
              {check.error && <p className="test-check-error">{check.error}</p>}
              {check.cleanup_error && <p className="test-check-error">会话释放失败。{check.cleanup_error}</p>}
              {Boolean(check.phases?.length) && <ul className="bfd-verification-phases">
                {check.phases?.map((phase) => <li key={phase.name}>{phaseLabels[phase.name] || phase.name}</li>)}
              </ul>}
              <div className="test-wire-grid">
                <Evidence title="A 端行为" value={{ 状态: evidence?.worker, 事件: evidence?.worker_events, 事件记录截断: evidence?.worker_events_truncated }} />
                <Evidence title="验证对端观测" value={{ 事件: evidence?.client_events, 收发记录: evidence?.wire_trace, 收发记录截断: evidence?.wire_trace_truncated }} />
              </div>
              {release?.own_epoch_observed_down && <p className="field-help">已观测到本轮 AdminDown 释放。</p>}
            </details>
          );
        })}
      </div>
    </div>
  );
}

export default function BfdVerificationPanel({ instance, ready, disconnected, operationsLocked, hasUnappliedConfig }: {
  instance: BfdWorkspaceTarget;
  ready: boolean;
  disconnected: boolean;
  operationsLocked: boolean;
  hasUnappliedConfig: boolean;
}) {
  const { snapshot, path, fetchError, startError, notice, submitting, waitingId, start } = useProtocolTests<BfdConfig>(instance.id);
  const submittingRef = useRef(false);
  const current = ownProtocolTest(snapshot?.current || null, instance.id, waitingId);
  const running = snapshot?.current?.status === "running";
  const canStart = ready && instance.enabled && Boolean(instance.applied_config) &&
    !operationsLocked && !submitting && !waitingId && !running && !fetchError &&
    path === "session" && snapshot?.cases.includes("ALL");
  const applied = !disconnected && instance.status === "running" ? instance.applied_config : null;
  const availability = disconnected ? "管理端连接中断，验证状态待确认。" :
    instance.status === "stopped" ? "请先启动 A 端。" :
    operationsLocked ? "等待 A 端操作完成。" : !ready ? "等待 A 端运行态就绪。" : "";

  async function verify() {
    if (!canStart || submittingRef.current) return;
    submittingRef.current = true;
    try {
      await start("ALL");
    } finally {
      submittingRef.current = false;
    }
  }

  return (
    <section className="panel" aria-labelledby="workspace-verification">
      <div className="panel-heading"><h2 id="workspace-verification" tabIndex={-1}>验证 A 端</h2></div>
      <div className="bfd-verification-body">
        <p>在管理机上临时启动对端，验证 A 端当前生效场景，计划两个独立会话轮次。对端地址须属于管理机，端点须空闲。</p>
        {applied && <div className="test-snapshot">
          <strong>当前生效场景 · {bfdModeLabels[applied.scenario.mode]}</strong>
          <span>{bfdDescription(applied)}</span>
        </div>}
        {applied && hasUnappliedConfig && <p className="test-config-notice">存在未应用的修改，本次验证使用当前生效配置。</p>}
        <div className="bfd-verification-actions">
          <button type="button" className="button primary" disabled={!canStart} onClick={() => void verify()}>验证当前场景</button>
          {availability && <span className="muted">{availability}</span>}
          {(submitting || waitingId) && !current && <span role="status">{submitting ? "正在提交验证…" : "已受理，正在查询验证状态…"}</span>}
        </div>
        {fetchError && <p className="test-error" role="alert">验证状态待确认。{fetchError}</p>}
        {startError && <p className="test-error" role="alert">{startError}</p>}
        {notice && <p className="test-config-notice" role="status">{notice}</p>}
        {current && <VerificationResult run={current} instance={instance} retained={Boolean(startError || fetchError)} />}
      </div>
    </section>
  );
}
