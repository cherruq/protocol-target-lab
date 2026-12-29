import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import Iec101ConfigForm from "./Iec101ConfigForm";
import Iec101VerificationPanel from "./Iec101VerificationPanel";
import {
  iec101Description,
  sameIec101Config,
  type Iec101Config,
} from "./iec101-config.ts";

export type Iec101WorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: Iec101Config;
  applied_config: Iec101Config | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type Iec101Connection = {
  host: string;
  endpoints: { single: string; double: string };
  ports: { single: number; double: number };
  serial: Iec101Config["serial"];
  channel_widths: Record<
    "single" | "double",
    {
      link: number;
      cot: number;
      ca: number;
      ioa: number;
      originator_encoded: boolean;
    }
  >;
  test_host_serial_paths: string[];
  commands: string[];
  notes: string[];
};

export default function Iec101Workspace({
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
  instance: Iec101WorkspaceTarget;
  status: ReactNode;
  draft: Iec101Config;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: Iec101Config) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<Iec101Connection | null>(null);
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
      !sameIec101Config(instance.applied_config, instance.config),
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

  const endpointKey = endpoint ? JSON.stringify(endpoint) : "";

  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpoint) return;
    void invokeRole<Iec101Connection>("iec101_slave", "connection")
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
    endpointKey,
  ]);

  return (
    <div className="iec101-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="iec101-slave-operations">
          <div className="panel-heading">
            <h2 id="iec101-slave-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="iec101-panel-body">
            <p className="iec101-endpoint">
              {endpoint ? (
                <>
                  <code>
                    single tcp://{endpoint.bind_ip}:{endpoint.single.port} ·
                    double tcp://{endpoint.bind_ip}:{endpoint.double.port}
                  </code>
                  <span>
                    lib60870-C 2.4.1 原生双通道 PTY / TCP ·{" "}
                    {running ? "当前生效双通道参数" : "下次启动双通道参数"}
                  </span>
                </>
              ) : (
                "双通道接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{iec101Description(endpoint)}</p>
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
          aria-labelledby="iec101-slave-configuration"
        >
          <div className="panel-heading">
            <h2 id="iec101-slave-configuration" tabIndex={-1}>
              双通道与遥信参数
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <Iec101ConfigForm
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
                保存只修改草稿配置；显式启动或重启后两个通道按同一份快照同时生效。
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

      <section className="panel" aria-labelledby="iec101-slave-connection">
        <div className="panel-heading">
          <h2 id="iec101-slave-connection">双通道与本地串口桥接入</h2>
        </div>
        <div className="iec101-connection">
          {connectionError && (
            <p className="inline-error" role="alert">
              无法读取接入信息：{connectionError}
            </p>
          )}
          {!connection && !connectionError && (
            <p className="muted">
              {endpoint ? "正在读取接入信息…" : "等待双通道接入信息。"}
            </p>
          )}
          {endpoint && connection && (
            <>
              <div className="iec101-connection-channels">
                <span>
                  single 入口（1/1/1/1）：
                  <code>{connection.endpoints.single}</code>
                </span>
                <span>
                  double 入口（2/2/2/3）：
                  <code>{connection.endpoints.double}</code>
                </span>
                <span>
                  测试主机本地串口路径（可选 helper）：
                  <code>{connection.test_host_serial_paths.join(" · ")}</code>
                </span>
              </div>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="iec101-notes">
                  {connection.notes.map((note) => (
                    <li key={note}>{note}</li>
                  ))}
                </ul>
              )}
            </>
          )}
        </div>
      </section>

      {logs}

      <Iec101VerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
