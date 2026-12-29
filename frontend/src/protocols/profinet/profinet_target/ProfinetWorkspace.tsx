import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import { runtimeHeartbeatAge } from "../../../shared/runtime-status.ts";
import useRuntimeSnapshot from "../../../shared/useRuntimeSnapshot";
import ProfinetConfigForm from "./ProfinetConfigForm";
import ProfinetConnectionHelp, {
  type ProfinetConnectionInfo,
} from "./ProfinetConnectionHelp";
import ProfinetRuntimePanel from "./ProfinetRuntimePanel";
import ProfinetVerificationPanel from "./ProfinetVerificationPanel";
import {
  profinetDescription,
  sameProfinetConfig,
  type ProfinetConfig,
} from "./profinet-config.ts";
import {
  currentProfinetRuntime,
  profinetAllLocalReady,
} from "./profinet-runtime.ts";

export type ProfinetWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: ProfinetConfig;
  applied_config: ProfinetConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

export default function ProfinetWorkspace({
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
  instance: ProfinetWorkspaceTarget;
  status: ReactNode;
  draft: ProfinetConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: ProfinetConfig) => void;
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
      currentProfinetRuntime,
      1000,
      "profinet_target",
    );

  const workerAge = runtime
    ? runtimeHeartbeatAge(
        runtime.event_loop_age_ms,
        receivedAt,
        now,
        snapshot?.sample_age_ms ?? 0,
      )
    : Infinity;
  const nativeAge =
    runtime && typeof runtime.components.dcp?.tick_age_ms === "number"
      ? runtimeHeartbeatAge(
          runtime.components.dcp.tick_age_ms,
          receivedAt,
          now,
          snapshot?.sample_age_ms ?? 0,
        )
      : Infinity;
  const ready = profinetAllLocalReady(runtime, workerAge, nativeAge);

  const [connection, setConnection] = useState<ProfinetConnectionInfo | null>(
    null,
  );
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
      !sameProfinetConfig(instance.applied_config, instance.config),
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
    ? "管理端连接中断，三节点运行态待确认。"
    : instance.status !== "running"
      ? "PROFINET 目标服务未运行，启动后可读取原生 DCP 当前/NV 内存、持久存储、OS 应用与 PTCP N/F 计数。"
      : snapshotExpired && snapshot?.available
        ? "运行态快照已过期，正在重新核对。"
        : snapshot?.reason ||
          (snapshot
            ? "运行态尚不可用，等待原生 p-net 与 PTCP 节点绑定就绪。"
            : "正在读取 PROFINET 三节点只读运行态…");

  const endpointKey = endpoint ? JSON.stringify(endpoint) : "";
  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpointKey) return;
    void invokeRole<ProfinetConnectionInfo>("profinet_target", "connection")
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
    <div className="profinet-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="profinet-operations">
          <div className="panel-heading">
            <h2 id="profinet-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="profinet-panel-body">
            <p className="profinet-endpoint">
              {endpoint ? (
                <>
                  <code>
                    DCP {endpoint.dcp.mac} · PTCP-N {endpoint.ptcp_n.scenario.mode} ·
                    PTCP-F {endpoint.ptcp_f.scenario.mode}
                  </code>
                  <span>
                    {running ? "当前生效配置" : "下次启动配置"} · EtherType 0x8892（owned-data-l2）
                  </span>
                </>
              ) : (
                "生效配置待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{profinetDescription(endpoint)}</p>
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
          aria-labelledby="profinet-configuration"
        >
          <div className="panel-heading">
            <h2 id="profinet-configuration" tabIndex={-1}>
              PROFINET 三节点 MAC、DCP 初值与 PTCP 场景
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <ProfinetConfigForm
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
              <p>
                保存只更新完整启动配置，不发送 DCP Set；重启后应用新 PTCP/MAC 参数，已有原生存储仍优先于初始 DCP 参数。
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

      <ProfinetConnectionHelp
        connection={connection}
        error={connectionError}
      />

      <ProfinetRuntimePanel
        runtime={runtime}
        workerAge={workerAge}
        nativeAge={nativeAge}
        unavailable={unavailable}
        error={error}
      />

      {logs}

      <ProfinetVerificationPanel
        instance={instance}
        ready={ready}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
