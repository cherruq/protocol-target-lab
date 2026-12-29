import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import { runtimeHeartbeatAge } from "../../../shared/runtime-status.ts";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";
import LldpConfigForm from "./LldpConfigForm";
import LldpConnectionHelp, {
  type LldpConnectionInfo,
} from "./LldpConnectionHelp";
import LldpRuntimePanel from "./LldpRuntimePanel";
import LldpVerificationPanel from "./LldpVerificationPanel";
import {
  lldpDescription,
  sameLldpConfig,
  type LldpConfig,
} from "./lldp-config.ts";
import { currentLldpRuntime, lldpLocalReady } from "./lldp-runtime.ts";

export type LldpWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: LldpConfig;
  applied_config: LldpConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

export default function LldpWorkspace({
  instance,
  status,
  draft,
  dirty,
  disconnected,
  locked,
  busy,
  feedback,
  onEdit,
  onSave,
  onOperate,
  logs,
}: {
  instance: LldpWorkspaceTarget;
  status: ReactNode;
  draft: LldpConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: LldpConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const { runtime, snapshot, snapshotExpired, receivedAt, now, error } =
    useRuntimeSnapshot(
      {
        id: instance.id,
        containerId: instance.container_id,
        status: instance.status,
        disconnected,
      },
      currentLldpRuntime,
      1000,
      "lldp_agent",
    );

  const workerAge = runtime
    ? runtimeHeartbeatAge(
        runtime.event_loop_age_ms,
        receivedAt,
        now,
        snapshot?.sample_age_ms ?? 0,
      )
    : Infinity;
  const ready = lldpLocalReady(runtime, workerAge);

  const [connection, setConnection] = useState<LldpConnectionInfo | null>(null);
  const [connectionError, setConnectionError] = useState("");
  const running = instance.status === "running";
  const endpoint = disconnected
    ? null
    : running
      ? instance.applied_config
      : instance.status === "stopped" ||
          (!instance.enabled && !instance.container_id)
        ? instance.config
        : null;
  const pending = Boolean(
    running &&
      instance.applied_config &&
      !sameLldpConfig(instance.applied_config, instance.config),
  );
  const configLabel = dirty
    ? "有未保存修改"
    : disconnected
      ? "生效状态待确认"
      : pending
        ? "已保存，待应用"
        : running && instance.applied_config
          ? "已生效"
          : instance.status === "stopped"
            ? "已保存，启动后生效"
            : "已保存，等待应用结果";

  const unavailable = disconnected
    ? "管理端连接中断，LLDP 运行态待确认。"
    : instance.status !== "running"
      ? "LLDP Agent 未运行，启动后可查看 lldpd 本机 Chassis、发现邻居表与 0x88CC 帧计数。"
      : snapshotExpired && snapshot?.available
        ? "运行态快照已过期，正在重新核对。"
        : snapshot?.reason ||
          (snapshot
            ? "运行态尚不可用，等待 lldpd 与管理观察器绑定就绪。"
            : "正在读取 LLDP 运行态与邻居发现表…");

  const endpointKey = endpoint ? JSON.stringify(endpoint) : "";
  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpointKey) return;
    void invokeRole<LldpConnectionInfo>("lldp_agent", "connection")
      .then((value) => {
        if (!disposed) setConnection(value);
      })
      .catch((cause: Error) => {
        if (!disposed) setConnectionError(cause.message);
      });
    return () => {
      disposed = true;
    };
  }, [disconnected, instance.status, instance.container_id, endpointKey]);

  return (
    <div className="lldp-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="lldp-operations">
          <div className="panel-heading">
            <h2 id="lldp-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="lldp-panel-body">
            <p className="lldp-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {endpoint.system_name} · {endpoint.agent_mac.toLowerCase()} ·{" "}
                    {endpoint.receive_only
                      ? "rx-only"
                      : `tx ${endpoint.tx_interval}s / TTL ${endpoint.tx_interval * endpoint.tx_hold}s`}
                  </code>
                  <span>
                    {running ? "当前生效配置" : "下次启动配置"} · EtherType 0x88CC →
                    01:80:c2:00:00:0e（owned-data-l2）
                  </span>
                </>
              ) : (
                "生效配置待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{lldpDescription(endpoint)}</p>
            )}
            <div className="instance-actions">
              <button
                type="button"
                className={!running && !dirty ? "button primary" : "button"}
                disabled={locked || running}
                onClick={() => onOperate("start")}
              >
                {busy === "start" ? "正在启动…" : "启动"}
              </button>
              <button
                type="button"
                className="button"
                disabled={locked || instance.status === "stopped"}
                onClick={() => onOperate("stop")}
              >
                {busy === "stop" ? "正在停止…" : "停止"}
              </button>
              <button
                type="button"
                className={
                  running && pending && !dirty ? "button primary" : "button"
                }
                disabled={locked}
                onClick={() => onOperate("restart")}
              >
                {busy === "restart" ? "正在重启…" : "重启并应用"}
              </button>
            </div>
            {dirty && <p className="field-help">启动和重启使用上次保存的配置。</p>}
            {instance.error && (
              <p className="inline-error" role="alert">
                {instance.error}
              </p>
            )}
          </div>
        </section>

        <section className="panel config-panel" aria-labelledby="lldp-configuration">
          <div className="panel-heading">
            <h2 id="lldp-configuration" tabIndex={-1}>
              LLDP TLV、周期与双网桥 MAC 配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <LldpConfigForm config={draft} onChange={onEdit} disabled={locked} />
            {feedback && (
              <p
                className={`action-feedback ${feedback.kind}`}
                role={feedback.kind === "error" ? "alert" : "status"}
              >
                {feedback.message}
              </p>
            )}
            <div className="form-footer">
              <p>保存后点击“重启并应用”使新 TLV、周期或 rx-only 模式生效于 lldpd。</p>
              <button
                type="submit"
                className={dirty ? "button primary" : "button"}
                disabled={locked}
              >
                {busy === "save" ? "正在保存…" : "保存配置"}
              </button>
            </div>
          </form>
        </section>
      </div>

      <LldpConnectionHelp connection={connection} error={connectionError} />

      <LldpRuntimePanel
        runtime={runtime}
        workerAge={workerAge}
        unavailable={unavailable}
        error={error}
      />

      {logs}

      <LldpVerificationPanel
        instance={instance}
        ready={ready}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
