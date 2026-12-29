import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import Dlt645ConfigForm from "./Dlt645ConfigForm";
import Dlt645VerificationPanel from "./Dlt645VerificationPanel";
import {
  dlt645Description,
  sameDlt645Config,
  type Dlt645Config,
} from "./dlt645-config.ts";

export type Dlt645WorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: Dlt645Config;
  applied_config: Dlt645Config | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type Dlt645Connection = {
  base_url: string;
  host: string;
  port: number;
  wire_profile: string;
  startup_meter_address: string;
  commands: string[];
  notes: string[];
};

export default function Dlt645Workspace({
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
  instance: Dlt645WorkspaceTarget;
  status: ReactNode;
  draft: Dlt645Config;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: Dlt645Config) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<Dlt645Connection | null>(null);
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
      !sameDlt645Config(instance.applied_config, instance.config),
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

  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpoint) return;
    void invokeRole<Dlt645Connection>("dlt645_meter", "connection")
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
    endpoint?.meter_address,
  ]);

  return (
    <div className="dlt645-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="dlt645-meter-operations">
          <div className="panel-heading">
            <h2 id="dlt645-meter-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="dlt645-panel-body">
            <p className="dlt645-endpoint">
              {endpoint ? (
                <>
                  <code>
                    tcp://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    {endpoint.wire_profile} ·{" "}
                    {running ? "当前生效启动参数（非实时表状态）" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{dlt645Description(endpoint)}</p>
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
          aria-labelledby="dlt645-meter-configuration"
        >
          <div className="panel-heading">
            <h2 id="dlt645-meter-configuration" tabIndex={-1}>
              软件电表启动配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <Dlt645ConfigForm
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
              <p>保存不会改变运行中的服务；重启后按新启动初值重新初始化。</p>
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

      <section className="panel" aria-labelledby="dlt645-meter-connection">
        <div className="panel-heading">
          <h2 id="dlt645-meter-connection">接入信息</h2>
        </div>
        <div className="dlt645-connection">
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
              <p className="dlt645-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  线格式 {connection.wire_profile} · 启动表地址{" "}
                  <code>{connection.startup_meter_address}</code>
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="dlt645-notes">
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

      <Dlt645VerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
