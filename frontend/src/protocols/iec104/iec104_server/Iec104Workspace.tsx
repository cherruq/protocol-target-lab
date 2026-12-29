import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import Iec104ConfigForm from "./Iec104ConfigForm";
import Iec104VerificationPanel from "./Iec104VerificationPanel";
import {
  iec104StartupDescription,
  sameIec104Config,
  type Iec104Config,
} from "./iec104-config.ts";

export type Iec104WorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: Iec104Config;
  applied_config: Iec104Config | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type Iec104Connection = {
  base_url: string;
  host: string;
  port: number;
  max_connections: number;
  points: Iec104Config["points"];
  features: string[];
  commands: string[];
  notes: string[];
};

export default function Iec104Workspace({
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
  instance: Iec104WorkspaceTarget;
  status: ReactNode;
  draft: Iec104Config;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: Iec104Config) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<Iec104Connection | null>(null);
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
      !sameIec104Config(instance.applied_config, instance.config),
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
    void invokeRole<Iec104Connection>("iec104_server", "connection")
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
    <div className="iec104-workspace">
      <div className="workspace-primary-row is-wide">
        <section className="panel" aria-labelledby="iec104-server-operations">
          <div className="panel-heading">
            <h2 id="iec104-server-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="iec104-panel-body">
            <p className="iec104-endpoint">
              {endpoint ? (
                <>
                  <code>
                    iec104://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    c104 2.2.1 + incremental-v1 · 明文 TCP ·{" "}
                    {running ? "当前生效启动参数（非实时点值）" : "下次启动参数"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{iec104StartupDescription(endpoint)}</p>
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
          aria-labelledby="iec104-server-configuration"
        >
          <div className="panel-heading">
            <h2 id="iec104-server-configuration" tabIndex={-1}>
              监听与点表启动参数
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <Iec104ConfigForm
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
                保存只修改草稿配置；显式启动或重启后按上述初值重新初始化模拟点表。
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

      <section className="panel" aria-labelledby="iec104-server-connection">
        <div className="panel-heading">
          <h2 id="iec104-server-connection">接入信息</h2>
        </div>
        <div className="iec104-connection">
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
              <p className="iec104-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  支持能力{" "}
                  <code>{connection.features.join(" / ")}</code> · 最大连接数{" "}
                  <code>{connection.max_connections}</code>
                </span>
              </p>
              <div className="iec104-connection-points">
                <span>
                  单点 <code>M_SP_NA_1</code>：CA{" "}
                  <code>{connection.points.single.ca}</code> / IOA{" "}
                  <code>{connection.points.single.ioa}</code>（初值{" "}
                  <code>{String(connection.points.single.value)}</code>）
                </span>
                <span>
                  测量 <code>M_ME_NC_1</code>：CA{" "}
                  <code>{connection.points.measured.ca}</code> / IOA{" "}
                  <code>{connection.points.measured.ioa}</code>（初值{" "}
                  <code>{connection.points.measured.value}</code>）
                </span>
                <span>
                  命令 <code>C_SC_NA_1 DIRECT</code>：CA{" "}
                  <code>{connection.points.command.ca}</code> / IOA{" "}
                  <code>{connection.points.command.ioa}</code> → 单点 CA{" "}
                  <code>{connection.points.single.ca}</code> / IOA{" "}
                  <code>{connection.points.single.ioa}</code>
                </span>
              </div>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="iec104-notes">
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

      <Iec104VerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
