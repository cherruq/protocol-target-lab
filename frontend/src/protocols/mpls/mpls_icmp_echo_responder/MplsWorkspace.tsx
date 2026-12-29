import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import { runtimeHeartbeatAge } from "../../../shared/runtime-status.ts";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";
import MplsConfigForm from "./MplsConfigForm";
import MplsConnectionHelp, {
  type MplsConnectionInfo,
} from "./MplsConnectionHelp";
import MplsRuntimePanel from "./MplsRuntimePanel";
import MplsVerificationPanel from "./MplsVerificationPanel";
import {
  mplsDescription,
  mplsLinkModeLabels,
  sameMplsConfig,
  type MplsConfig,
} from "./mpls-config.ts";
import { currentMplsRuntime, mplsRuntimeIsReady } from "./mpls-runtime.ts";

export type MplsWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: MplsConfig;
  applied_config: MplsConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

export default function MplsWorkspace({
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
  instance: MplsWorkspaceTarget;
  status: ReactNode;
  draft: MplsConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: MplsConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [interfaceDraft, setInterfaceDraft] = useState(
    draft.link.mode === "host-interface" ? draft.link.interface : "",
  );
  const { runtime, snapshot, snapshotExpired, receivedAt, now, error } =
    useRuntimeSnapshot(
      {
        id: instance.id,
        containerId: instance.container_id,
        status: instance.status,
        disconnected,
      },
      currentMplsRuntime,
      1000,
      "mpls_icmp_echo_responder",
    );
  const heartbeatAge = runtime
    ? runtimeHeartbeatAge(
        runtime.event_loop_age_ms,
        receivedAt,
        now,
        snapshot?.sample_age_ms ?? 0,
      )
    : Infinity;
  const ready = mplsRuntimeIsReady(runtime, heartbeatAge);

  const [connection, setConnection] = useState<MplsConnectionInfo | null>(null);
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
      !sameMplsConfig(instance.applied_config, instance.config),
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
      ? "MPLS 目标服务未运行，启动后可读取私有观察器、AF_PACKET 套接字与 cBPF 过滤器核验信息。"
      : snapshotExpired && snapshot?.available
        ? "运行态快照已过期，正在重新核对。"
        : snapshot?.reason ||
          (snapshot
            ? "运行态尚不可用，等待套接字绑定与主循环就绪。"
            : "正在读取 MPLS 只读运行态…");

  const endpointKey = endpoint ? JSON.stringify(endpoint) : "";
  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpointKey) return;
    void invokeRole<MplsConnectionInfo>(
      "mpls_icmp_echo_responder",
      "connection",
    )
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
    <div className="mpls-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="mpls-operations">
          <div className="panel-heading">
            <h2 id="mpls-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="mpls-panel-body">
            <p className="mpls-endpoint">
              {endpoint ? (
                <>
                  <code>
                    MPLS label {endpoint.label} ·{" "}
                    {mplsLinkModeLabels[endpoint.link.mode]} ·{" "}
                    {endpoint.scenario.mode}
                  </code>
                  <span>
                    {running ? "当前生效配置" : "下次启动配置"} · EtherType 0x8847 请求 / 0x0800 输出
                  </span>
                </>
              ) : (
                "生效配置待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{mplsDescription(endpoint)}</p>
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
          aria-labelledby="mpls-configuration"
        >
          <div className="panel-heading">
            <h2 id="mpls-configuration" tabIndex={-1}>
              MPLS 软件角色、标签与目标场景
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <MplsConfigForm
              config={draft}
              onChange={onEdit}
              disabled={locked}
              interfaceDraft={interfaceDraft}
              onInterfaceDraftChange={setInterfaceDraft}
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
              <p>保存不会改变运行中的 MPLS 容器；重启后生效。</p>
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

      <MplsConnectionHelp connection={connection} error={connectionError} />

      <MplsRuntimePanel
        runtime={runtime}
        heartbeatAge={heartbeatAge}
        unavailable={unavailable}
        error={error}
      />

      {logs}

      <MplsVerificationPanel
        instance={instance}
        ready={ready}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
