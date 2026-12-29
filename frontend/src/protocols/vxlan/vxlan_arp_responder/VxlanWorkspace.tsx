import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import { runtimeHeartbeatAge } from "../../../shared/runtime-status.ts";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";
import VxlanConfigForm from "./VxlanConfigForm";
import VxlanRuntimePanel from "./VxlanRuntimePanel";
import VxlanVerificationPanel from "./VxlanVerificationPanel";
import {
  sameVxlanConfig,
  vxlanDescription,
  vxlanModeLabels,
  type VxlanConfig,
} from "./vxlan-config.ts";
import { currentVxlanRuntime, vxlanRuntimeIsReady } from "./vxlan-runtime.ts";

export type VxlanWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: VxlanConfig;
  applied_config: VxlanConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type VxlanConnection = {
  base_url: string;
  host: string;
  port: number;
  peer_ip: string;
  peer_port: number;
  source_port: number;
  vni: number;
  scenario: { mode: string };
  commands: string[];
  client_execution?: {
    receiver_ip: string;
    receiver_port: number;
    observer: string;
  };
  notes: string[];
};

export default function VxlanWorkspace({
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
  instance: VxlanWorkspaceTarget;
  status: ReactNode;
  draft: VxlanConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: VxlanConfig) => void;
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
      currentVxlanRuntime,
      1000,
      "vxlan_arp_responder",
    );
  const heartbeatAge = runtime
    ? runtimeHeartbeatAge(
        runtime.event_loop_age_ms,
        receivedAt,
        now,
        snapshot?.sample_age_ms ?? 0,
      )
    : Infinity;
  const ready = vxlanRuntimeIsReady(runtime, heartbeatAge);

  const [connection, setConnection] = useState<VxlanConnection | null>(null);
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
      !sameVxlanConfig(instance.applied_config, instance.config),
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
    ? "管理端连接中断，运行态待确认。"
    : instance.status !== "running"
      ? "VXLAN 服务未运行，启动后可读取私有观察器运行态。"
      : snapshotExpired && snapshot?.available
        ? "运行态快照已过期，正在重新核对。"
        : snapshot?.reason ||
          (snapshot
            ? "运行态尚不可用，等待本地套接字与主循环就绪。"
            : "正在读取 VXLAN 只读运行态…");

  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpoint) return;
    void invokeRole<VxlanConnection>("vxlan_arp_responder", "connection")
      .then((value) => {
        if (!disposed) setConnection(value);
      })
      .catch((cause: Error) => {
        if (!disposed) setConnectionError(cause.message);
      });
    return () => {
      disposed = true;
    };
  }, [
    disconnected,
    instance.status,
    instance.container_id,
    endpoint?.bind_ip,
    endpoint?.port,
    endpoint?.peer_ip,
    endpoint?.peer_port,
    endpoint?.source_port,
    endpoint?.vni,
    endpoint?.inner_ip,
    endpoint?.inner_mac,
    endpoint?.requester_ip,
    endpoint?.requester_mac,
    endpoint?.reply_padding,
    endpoint?.scenario.mode,
  ]);

  return (
    <div className="vxlan-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="vxlan-operations">
          <div className="panel-heading">
            <h2 id="vxlan-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="vxlan-panel-body">
            <p className="vxlan-endpoint">
              {endpoint ? (
                <>
                  <code>
                    vxlan://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    固定回程 {endpoint.peer_ip}:{endpoint.peer_port} · VNI{" "}
                    {endpoint.vni} · {vxlanModeLabels[endpoint.scenario.mode]} ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{vxlanDescription(endpoint)}</p>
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
            {dirty && (
              <p className="field-help">启动和重启使用上次保存的配置。</p>
            )}
            {instance.error && (
              <p className="inline-error" role="alert">
                {instance.error}
              </p>
            )}
          </div>
        </section>

        <section
          className="panel config-panel"
          aria-labelledby="vxlan-configuration"
        >
          <div className="panel-heading">
            <h2 id="vxlan-configuration" tabIndex={-1}>
              VXLAN ARP 目标配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <VxlanConfigForm
              config={draft}
              onChange={onEdit}
              disabled={locked}
            />
            {feedback && (
              <p
                className={`action-feedback ${feedback.kind}`}
                role={feedback.kind === "error" ? "alert" : "status"}
              >
                {feedback.message}
              </p>
            )}
            <div className="form-footer">
              <p>保存不会改变运行中的服务；重启后生效。</p>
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

      <section className="panel" aria-labelledby="vxlan-connection">
        <div className="panel-heading">
          <h2 id="vxlan-connection">接入与固定回程说明</h2>
        </div>
        <div className="vxlan-connection">
          {connectionError && (
            <p className="inline-error" role="alert">
              无法读取接入信息：{connectionError}
            </p>
          )}
          {!connection && !connectionError && (
            <p className="muted">
              {endpoint ? "正在读取接入信息…" : "接入信息待确认。"}
            </p>
          )}
          {endpoint && connection && (
            <>
              <p className="vxlan-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  源端口 {connection.source_port} → 固定对端{" "}
                  {connection.peer_ip}:{connection.peer_port} · VNI{" "}
                  {connection.vni}
                </span>
              </p>
              {connection.client_execution && (
                <p className="field-help">
                  {connection.client_execution.observer}
                </p>
              )}
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="vxlan-notes">
                  {connection.notes.map((note) => (
                    <li key={note}>{note}</li>
                  ))}
                </ul>
              )}
            </>
          )}
        </div>
      </section>

      <VxlanRuntimePanel
        runtime={runtime}
        heartbeatAge={heartbeatAge}
        unavailable={unavailable}
        error={error}
      />

      {logs}

      <VxlanVerificationPanel
        instance={instance}
        ready={ready}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
