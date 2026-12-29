import type { FormEvent, ReactNode } from "react";
import BfdConfigForm from "./BfdConfigForm";
import BfdRuntimePanel from "./BfdRuntimePanel";
import BfdVerificationPanel from "./BfdVerificationPanel";
import { BFD_CONTROL_PORT, bfdDescription, bfdModeLabels, sameBfdConfig, type BfdConfig } from "./bfd-config";
import { bfdHeartbeatAge, bfdPeerObservation, bfdRuntimeIsReady, bfdStateLabels, currentBfdRuntime } from "./bfd-runtime";
import { bfdEndpointConfig, type BfdWorkspaceTarget } from "./bfd-workspace";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";

export default function BfdWorkspace({
  instance, status, draft, dirty, disconnected, locked, busy, feedback,
  onEdit, onSave, onOperate, logs,
}: {
  instance: BfdWorkspaceTarget;
  status: ReactNode;
  draft: BfdConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: BfdConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const { runtime, snapshot, receivedAt, now, snapshotExpired, error } = useRuntimeSnapshot({
    id: instance.id, containerId: instance.container_id, status: instance.status, disconnected,
  }, currentBfdRuntime, 1000, "bfd_peer");
  const heartbeatAge = runtime ? bfdHeartbeatAge(runtime.event_loop_age_ms, receivedAt, now, snapshot?.sample_age_ms ?? 0) : Infinity;
  const live = bfdRuntimeIsReady(runtime, heartbeatAge) ? runtime : null;
  const peer = live && bfdPeerObservation(live);
  const endpoint = bfdEndpointConfig(instance, disconnected);
  const running = instance.status === "running";
  const stopped = instance.status === "stopped";
  const pending = Boolean(
    running &&
      instance.applied_config &&
      !sameBfdConfig(instance.config, instance.applied_config),
  );
  const configLabel = dirty ? "有未保存修改" : disconnected ? "生效状态待确认" : pending ? "已保存，待应用" :
    running && instance.applied_config ? "已生效" : stopped ? "已保存，启动后生效" :
      instance.status === "error" ? "已保存，应用状态异常" : "已保存，等待应用结果";
  const unavailable = disconnected ? "连接中断，运行态待确认。" : stopped ? "A 端已停止。" : !running ? "等待 A 端运行。" :
    error || snapshot?.reason || (snapshotExpired && snapshot?.available ? "运行态已过期，状态待确认。" : "等待有效的运行态和主循环心跳。");

  return (
    <div className="bfd-workspace">
      <div className="bfd-peer-grid">
        <section className="panel" aria-labelledby="workspace-operations">
          <div className="panel-heading">
            <h2 id="workspace-operations" tabIndex={-1}>A 端 · 受管 Peer</h2>
            {status}
          </div>
          <div className="bfd-peer-body">
            <p className="bfd-endpoint">{endpoint ? <><code>{endpoint.config.bind_ip}:{BFD_CONTROL_PORT}</code> <span>UDP · {endpoint.config.interface}</span></> : "本地端点待确认"}</p>
            {endpoint && <p className="field-help">{endpoint.label} · {bfdModeLabels[endpoint.config.scenario.mode]}</p>}
            <dl>
              <div><dt>本地会话</dt><dd>{live ? bfdStateLabels[live.local_state] : stopped && !disconnected ? "未运行" : "待确认"}</dd></div>
            </dl>
            <div className="instance-actions">
              <button
                type="button"
                className={!running && !dirty ? "button primary" : "button"}
                disabled={locked || running}
                onClick={() => onOperate("start")}
              >
                {busy === "start" ? "正在启动…" : dirty ? "按已保存配置启动 A 端" : "启动 A 端"}
              </button>
              <button
                type="button"
                className="button"
                disabled={locked || stopped}
                onClick={() => onOperate("stop")}
              >
                {busy === "stop" ? "正在停止…" : "停止 A 端"}
              </button>
              <button
                type="button"
                className={running && pending && !dirty ? "button primary" : "button"}
                disabled={locked}
                onClick={() => onOperate("restart")}
              >
                {busy === "restart" ? "正在重启…" : dirty ? "重启并应用已保存配置" : "重启并应用配置"}
              </button>
            </div>
            {dirty && <p className="field-help">启动和重启使用上次保存的配置。</p>}
            {instance.error && <p className="inline-error" role="alert">{instance.error}</p>}
          </div>
        </section>
        <section className="panel" aria-labelledby="bfd-peer-title">
          <div className="panel-heading"><h2 id="bfd-peer-title">B 端 · 会话对端</h2></div>
          <div className="bfd-peer-body">
            <p className="bfd-endpoint">{endpoint ? <><code>{endpoint.config.peer_ip}:{BFD_CONTROL_PORT}</code> <span>UDP</span></> : "对端地址待确认"}</p>
            {endpoint && <p className="field-help">{endpoint.label} · A 端的固定对端地址</p>}
            <dl>
              <div><dt>A 端观测</dt><dd>{peer ? `最近通告 ${bfdStateLabels[peer.state]}` : live ? "尚未观测到对端" : stopped && !disconnected ? "A 端未运行" : "待确认"}</dd></div>
              {peer && <div><dt>最后有效接收</dt><dd>{peer.ageMs} ms 前{peer.timedOut && " · A 端检测接收超时"}</dd></div>}
            </dl>
            <details className="bfd-external-setup">
              <summary>外部接入参数</summary>
              {endpoint ? (
                <>
                  <dl>
                    <div><dt>B 端本地地址</dt><dd><code>{endpoint.config.peer_ip}:{BFD_CONTROL_PORT}</code></dd></div>
                    <div><dt>B 端目标地址</dt><dd><code>{endpoint.config.bind_ip}:{BFD_CONTROL_PORT}</code></dd></div>
                  </dl>
                  <p className="field-help">IPv4 单跳异步 BFD。B 端请选择其所在机器上对应本地地址的实际接口。</p>
                </>
              ) : <p className="field-help">待 A 端配置确认后可查看。</p>}
            </details>
          </div>
        </section>
      </div>

      <section className="panel config-panel" aria-labelledby="workspace-configuration">
        <div className="panel-heading">
          <h2 id="workspace-configuration" tabIndex={-1}>A 端配置</h2>
          <span className={`draft-label ${dirty ? "dirty" : ""}`}>{configLabel}</span>
        </div>
        <form onSubmit={onSave}>
          <BfdConfigForm config={draft} onChange={onEdit} disabled={locked} />
          {feedback && <p className={`action-feedback ${feedback.kind}`} role={feedback.kind === "error" ? "alert" : "status"}>
            {feedback.message}
          </p>}
          <div className="form-footer">
            <p>启动或重启时应用已保存配置。</p>
            <button
              type="submit"
              className={dirty ? "button primary" : "button"}
              disabled={locked}
            >
              {busy === "save" ? "正在保存…" : "保存配置"}
            </button>
          </div>
        </form>
        {endpoint && <div className="applied-config"><h3>{endpoint.label}</h3><p>{bfdDescription(endpoint.config)}</p></div>}
      </section>
      <BfdRuntimePanel runtime={live} heartbeatAge={heartbeatAge} unavailable={unavailable} />
      {logs}
      <BfdVerificationPanel instance={instance} ready={live !== null} disconnected={disconnected} operationsLocked={locked} hasUnappliedConfig={dirty || Boolean(pending)} />
    </div>
  );
}
