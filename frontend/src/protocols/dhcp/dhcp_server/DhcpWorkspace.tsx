import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import { runtimeHeartbeatAge } from "../../../shared/runtime-status.ts";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";
import DhcpConfigForm from "./DhcpConfigForm";
import DhcpConnectionHelp, {
  type DhcpConnectionInfo,
} from "./DhcpConnectionHelp";
import DhcpRuntimePanel from "./DhcpRuntimePanel";
import DhcpVerificationPanel from "./DhcpVerificationPanel";
import {
  dhcpDescription,
  sameDhcpConfig,
  type DhcpConfig,
} from "./dhcp-config.ts";
import { currentDhcpRuntime, dhcpLocalReady } from "./dhcp-runtime.ts";

export type DhcpWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: DhcpConfig;
  applied_config: DhcpConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

export default function DhcpWorkspace({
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
  instance: DhcpWorkspaceTarget;
  status: ReactNode;
  draft: DhcpConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: DhcpConfig) => void;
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
      currentDhcpRuntime,
      1000,
      "dhcp_server",
    );

  const workerAge = runtime
    ? runtimeHeartbeatAge(
        runtime.event_loop_age_ms,
        receivedAt,
        now,
        snapshot?.sample_age_ms ?? 0,
      )
    : Infinity;
  const ready = dhcpLocalReady(runtime, workerAge);

  const [connection, setConnection] = useState<DhcpConnectionInfo | null>(null);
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
      !sameDhcpConfig(instance.applied_config, instance.config),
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
    ? "管理端连接中断，DHCP 运行态待确认。"
    : instance.status !== "running"
      ? "DHCP Server 未运行，启动后可查看 dnsmasq 活动租约表与 DORA 报文计数。"
      : snapshotExpired && snapshot?.available
        ? "运行态快照已过期，正在重新核对。"
        : snapshot?.reason ||
          (snapshot
            ? "运行态尚不可用，等待 dnsmasq 与管理观察器绑定就绪。"
            : "正在读取 DHCP 运行态与活动租约表…");

  const endpointKey = endpoint ? JSON.stringify(endpoint) : "";
  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpointKey) return;
    void invokeRole<DhcpConnectionInfo>("dhcp_server", "connection")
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
    <div className="dhcp-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="dhcp-operations">
          <div className="panel-heading">
            <h2 id="dhcp-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="dhcp-panel-body">
            <p className="dhcp-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {endpoint.server_ip}:67 · {endpoint.subnet_cidr} · 池{" "}
                    {endpoint.pool_start}–{endpoint.pool_end}
                  </code>
                  <span>
                    {running ? "当前生效配置" : "下次启动配置"} · RFC 2131
                    DHCPv4（owned-data-l2 隔离网桥，port=0 关闭 DNS）
                  </span>
                </>
              ) : (
                "生效配置待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{dhcpDescription(endpoint)}</p>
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

        <section
          className="panel config-panel"
          aria-labelledby="dhcp-configuration"
        >
          <div className="panel-heading">
            <h2 id="dhcp-configuration" tabIndex={-1}>
              DHCPv4 子网、地址池与下发选项配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <DhcpConfigForm config={draft} onChange={onEdit} disabled={locked} />
            {feedback && (
              <p
                className={`action-feedback ${feedback.kind}`}
                role={feedback.kind === "error" ? "alert" : "status"}
              >
                {feedback.message}
              </p>
            )}
            <div className="form-footer">
              <p>
                保存后点击“重启并应用”使新子网、地址池或下发选项生效于 dnsmasq。
              </p>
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

      <DhcpConnectionHelp connection={connection} error={connectionError} />

      <DhcpRuntimePanel
        runtime={runtime}
        workerAge={workerAge}
        unavailable={unavailable}
        error={error}
      />

      {logs}

      <DhcpVerificationPanel
        instance={instance}
        ready={ready}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
