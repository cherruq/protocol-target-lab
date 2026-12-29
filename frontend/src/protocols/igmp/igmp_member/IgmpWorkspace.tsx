import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import { runtimeHeartbeatAge } from "../../../shared/runtime-status.ts";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";
import IgmpConfigForm from "./IgmpConfigForm";
import IgmpConnectionHelp, {
  type IgmpConnectionInfo,
} from "./IgmpConnectionHelp";
import IgmpRuntimePanel from "./IgmpRuntimePanel";
import IgmpVerificationPanel from "./IgmpVerificationPanel";
import {
  igmpDescription,
  igmpLinkModeLabels,
  sameIgmpConfig,
  type IgmpConfig,
  type IgmpLinkDrafts,
} from "./igmp-config.ts";
import { currentIgmpRuntime, igmpRuntimeIsReady } from "./igmp-runtime.ts";

export type IgmpWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: IgmpConfig;
  applied_config: IgmpConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

export default function IgmpWorkspace({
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
  instance: IgmpWorkspaceTarget;
  status: ReactNode;
  draft: IgmpConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: IgmpConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [linkDrafts, setLinkDrafts] = useState<IgmpLinkDrafts>({});
  const { runtime, snapshot, snapshotExpired, receivedAt, now, error } =
    useRuntimeSnapshot(
      {
        id: instance.id,
        containerId: instance.container_id,
        status: instance.status,
        disconnected,
      },
      currentIgmpRuntime,
      1000,
      "igmp_member",
    );
  const sampleElapsed = runtimeHeartbeatAge(
    0,
    receivedAt,
    now,
    snapshot?.sample_age_ms ?? 0,
  );
  const heartbeatAge = runtime
    ? runtimeHeartbeatAge(
        runtime.event_loop_age_ms,
        receivedAt,
        now,
        snapshot?.sample_age_ms ?? 0,
      )
    : Infinity;
  const ready = igmpRuntimeIsReady(runtime, heartbeatAge);
  const testable = Boolean(runtime?.testability.available);

  const [connection, setConnection] = useState<IgmpConnectionInfo | null>(null);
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
      !sameIgmpConfig(instance.applied_config, instance.config),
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
      ? "IGMP 成员服务未运行，启动后可读取私有观察器与内核成员引用。"
      : snapshotExpired && snapshot?.available
        ? "运行态快照已过期，正在重新核对。"
        : snapshot?.reason ||
          (snapshot
            ? "运行态尚不可用，等待内核成员加入与主循环就绪。"
            : "正在读取 IGMP 只读运行态…");

  const endpointKey = endpoint ? JSON.stringify(endpoint) : "";
  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpointKey) return;
    void invokeRole<IgmpConnectionInfo>("igmp_member", "connection")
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
    <div className="igmp-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="igmp-operations">
          <div className="panel-heading">
            <h2 id="igmp-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="igmp-panel-body">
            <p className="igmp-endpoint">
              {endpoint ? (
                <>
                  <code>
                    IGMPv2 · {igmpLinkModeLabels[endpoint.link.mode]} ·{" "}
                    {endpoint.groups.length} 组
                  </code>
                  <span>
                    {running ? "当前生效配置" : "下次启动配置"} · IPv4 协议号 2（无应用端口）
                  </span>
                </>
              ) : (
                "生效配置待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{igmpDescription(endpoint)}</p>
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
          aria-labelledby="igmp-configuration"
        >
          <div className="panel-heading">
            <h2 id="igmp-configuration" tabIndex={-1}>
              IGMP 内核成员配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <IgmpConfigForm
              config={draft}
              linkDrafts={linkDrafts}
              onLinkDrafts={setLinkDrafts}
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
              <p>保存不会改变运行中的成员容器；重启后生效。</p>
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

      <IgmpConnectionHelp connection={connection} error={connectionError} />

      <IgmpRuntimePanel
        runtime={runtime}
        heartbeatAge={heartbeatAge}
        sampleElapsed={sampleElapsed}
        unavailable={unavailable}
        error={error}
      />

      {logs}

      <IgmpVerificationPanel
        instance={instance}
        ready={ready}
        testable={testable}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
