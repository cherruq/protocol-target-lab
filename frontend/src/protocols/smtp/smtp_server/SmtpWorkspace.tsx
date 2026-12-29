import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import SmtpConfigForm from "./SmtpConfigForm";
import SmtpVerificationPanel from "./SmtpVerificationPanel";
import {
  sameSmtpConfig,
  smtpDescription,
  type SmtpConfig,
} from "./smtp-config.ts";

export type SmtpWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: SmtpConfig;
  applied_config: SmtpConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type SmtpConnection = {
  base_url: string;
  host: string;
  port: number;
  hostname: string;
  starttls_enabled: boolean;
  auth_mode: string;
  username: string | null;
  response_mode: string;
  commands: string[];
  notes: string[];
};

export default function SmtpWorkspace({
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
  instance: SmtpWorkspaceTarget;
  status: ReactNode;
  draft: SmtpConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: SmtpConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<SmtpConnection | null>(null);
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
      !sameSmtpConfig(instance.applied_config, instance.config),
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
    void invokeRole<SmtpConnection>("smtp_server", "connection")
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
    endpoint?.hostname,
    endpoint?.starttls_enabled,
    endpoint?.auth_mode,
    endpoint?.username,
    endpoint?.max_message_bytes,
    endpoint?.max_connections,
    endpoint?.response_mode,
  ]);

  return (
    <div className="smtp-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="smtp-server-operations">
          <div className="panel-heading">
            <h2 id="smtp-server-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="smtp-panel-body">
            <p className="smtp-endpoint">
              {endpoint ? (
                <>
                  <code>
                    smtp://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    {endpoint.hostname} ·{" "}
                    {endpoint.starttls_enabled ? "STARTTLS" : "Plain TCP"} · AUTH{" "}
                    {endpoint.auth_mode} · {endpoint.response_mode} ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{smtpDescription(endpoint)}</p>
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
          aria-labelledby="smtp-server-configuration"
        >
          <div className="panel-heading">
            <h2 id="smtp-server-configuration" tabIndex={-1}>
              SMTP 服务配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <SmtpConfigForm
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
              <p>保存不会改变运行中的服务；重启后按新配置生效。</p>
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

      <section className="panel" aria-labelledby="smtp-server-connection">
        <div className="panel-heading">
          <h2 id="smtp-server-connection">接入信息</h2>
        </div>
        <div className="smtp-connection">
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
              <p className="smtp-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  主机名 <code>{connection.hostname}</code> ·{" "}
                  {connection.starttls_enabled ? "STARTTLS 开启" : "未启用 STARTTLS"}{" "}
                  · AUTH <code>{connection.auth_mode}</code> · 响应模式{" "}
                  <code>{connection.response_mode}</code>
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="smtp-notes">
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

      <SmtpVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
