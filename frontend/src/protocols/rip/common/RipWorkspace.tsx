import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import {
  runtimeHeartbeatAge,
  type RuntimeEnvelope,
} from "../../../shared/runtime-status.ts";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";
import RipConfigForm from "./RipConfigForm";
import RipConnectionHelp, { type RipConnectionInfo } from "./RipConnectionHelp";
import RipRuntimePanel from "./RipRuntimePanel";
import RipVerificationPanel from "./RipVerificationPanel";
import {
  ripDescription,
  sameRipConfig,
  type RipConfig,
  type RipSpec,
} from "./rip-config.ts";
import {
  currentRipRuntime,
  ripLocalReady,
  type RipRuntime,
} from "./rip-runtime.ts";

export type RipWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: RipConfig;
  applied_config: RipConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

export default function RipWorkspace({
  spec,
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
  spec: RipSpec;
  instance: RipWorkspaceTarget;
  status: ReactNode;
  draft: RipConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: RipConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const selectRuntime = useCallback(
    (
      envelope: RuntimeEnvelope<RipRuntime> | null,
      containerId: string | null,
    ) => currentRipRuntime(spec.ripVersion, envelope, containerId),
    [spec.ripVersion],
  );

  const { runtime, snapshot, snapshotExpired, receivedAt, now, error } =
    useRuntimeSnapshot(
      {
        id: instance.id,
        containerId: instance.container_id,
        status: instance.status,
        disconnected,
      },
      selectRuntime,
      1000,
      spec.roleId,
    );

  const workerAge = runtime
    ? runtimeHeartbeatAge(
        runtime.event_loop_age_ms,
        receivedAt,
        now,
        snapshot?.sample_age_ms ?? 0,
      )
    : Infinity;
  const ready = ripLocalReady(runtime, workerAge);

  const [connection, setConnection] = useState<RipConnectionInfo | null>(null);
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
      !sameRipConfig(spec, instance.applied_config, instance.config),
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
    ? `管理端连接中断，${spec.displayName} 运行态待确认。`
    : instance.status !== "running"
      ? `${spec.displayName} 未运行，启动后可查看 BIRD 实时路由表、活跃邻居与 UDP 520 报文计数。`
      : snapshotExpired && snapshot?.available
        ? "运行态快照已过期，正在重新核对。"
        : snapshot?.reason ||
          (snapshot
            ? "运行态尚不可用，等待 BIRD 与管理观察器绑定就绪。"
            : "正在读取 BIRD 路由表与运行态…");

  const endpointKey = endpoint ? JSON.stringify(endpoint) : "";
  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpointKey) return;
    void invokeRole<RipConnectionInfo>(spec.roleId, "connection")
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
    spec.roleId,
    disconnected,
    instance.status,
    instance.container_id,
    endpointKey,
  ]);

  const idPrefix = `rip-v${spec.ripVersion}`;

  return (
    <div className="rip-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby={`${idPrefix}-operations`}>
          <div className="panel-heading">
            <h2 id={`${idPrefix}-operations`} tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="rip-panel-body">
            <p className="rip-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {endpoint.router_ip}:520 · {endpoint.subnet_cidr} · Router ID{" "}
                    {endpoint.router_id}
                  </code>
                  <span>
                    {running ? "当前生效配置" : "下次启动配置"} · {spec.rfcLabel}
                    （{spec.modeLabel} · owned-data-l2 隔离网桥，不改内核路由表）
                  </span>
                </>
              ) : (
                "生效配置待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{ripDescription(spec, endpoint)}</p>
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
          aria-labelledby={`${idPrefix}-configuration`}
        >
          <div className="panel-heading">
            <h2 id={`${idPrefix}-configuration`} tabIndex={-1}>
              {spec.rfcLabel} 路由与网段配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <RipConfigForm
              spec={spec}
              config={draft}
              savedAuthPassword={instance.config.auth_password}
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
              <p>保存后点击“重启并应用”使新配置生效于 BIRD 2.20.1。</p>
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

      <RipConnectionHelp
        spec={spec}
        connection={connection}
        error={connectionError}
      />

      <RipRuntimePanel
        spec={spec}
        runtime={runtime}
        workerAge={workerAge}
        unavailable={unavailable}
        error={error}
      />

      {logs}

      <RipVerificationPanel
        spec={spec}
        instance={instance}
        ready={ready}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
