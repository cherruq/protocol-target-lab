import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import MailConfigForm from "./MailConfigForm";
import MailVerificationPanel from "./MailVerificationPanel";
import {
  mailDescription,
  sameMailConfig,
  type MailConfig,
  type MailSpec,
} from "./mail-config.ts";

export type MailWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: MailConfig;
  applied_config: MailConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type MailConnection = {
  base_url: string;
  tls_url: string | null;
  host: string;
  port: number;
  tls_enabled: boolean;
  tls_port: number | null;
  profile: string;
  rfc: string;
  username: string;
  allow_mailbox_write: boolean;
  max_connections: number;
  commands: string[];
  notes: string[];
};

export default function MailWorkspace({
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
  spec: MailSpec;
  instance: MailWorkspaceTarget;
  status: ReactNode;
  draft: MailConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: MailConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<MailConnection | null>(null);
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
      !sameMailConfig(instance.applied_config, instance.config),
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
    void invokeRole<MailConnection>(spec.roleId, "connection")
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
    endpoint?.bind_ip,
    endpoint?.port,
    endpoint?.tls_enabled,
    endpoint?.tls_port,
    endpoint?.username,
    endpoint?.password,
    endpoint?.allow_mailbox_write,
    endpoint?.max_connections,
  ]);

  const idPrefix = `mail-${spec.profile}`;

  return (
    <div className="mail-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby={`${idPrefix}-operations`}>
          <div className="panel-heading">
            <h2 id={`${idPrefix}-operations`} tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="mail-panel-body">
            <p className="mail-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {spec.scheme}://{endpoint.bind_ip}:{endpoint.port}
                    {endpoint.tls_enabled
                      ? ` · ${spec.tlsScheme}://${endpoint.bind_ip}:${endpoint.tls_port}`
                      : ""}
                  </code>
                  <span>
                    {spec.rfcLabel} ·{" "}
                    {endpoint.tls_enabled
                      ? `${spec.starttlsCommand} + ${spec.tlsScheme.toUpperCase()}`
                      : "Plain TCP"}{" "}
                    · {endpoint.allow_mailbox_write ? "可写临时邮箱" : "只读邮箱"}{" "}
                    · {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{mailDescription(spec, endpoint)}</p>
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
          aria-labelledby={`${idPrefix}-configuration`}
        >
          <div className="panel-heading">
            <h2 id={`${idPrefix}-configuration`} tabIndex={-1}>
              {spec.displayName} 配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <MailConfigForm
              spec={spec}
              config={draft}
              savedTlsPort={instance.config.tls_port}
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

      <section className="panel" aria-labelledby={`${idPrefix}-connection`}>
        <div className="panel-heading">
          <h2 id={`${idPrefix}-connection`}>接入信息</h2>
        </div>
        <div className="mail-connection">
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
              <p className="mail-endpoint">
                <code>
                  {connection.base_url}
                  {connection.tls_url ? ` · ${connection.tls_url}` : ""}
                </code>
                <span>
                  账号 <code>{connection.username}</code>（口令已脱敏） ·{" "}
                  {connection.tls_enabled
                    ? `${spec.starttlsCommand} / ${spec.tlsScheme.toUpperCase()} 开启`
                    : "未启用 TLS"}{" "}
                  · {connection.allow_mailbox_write ? "可写临时邮箱" : "只读邮箱"}
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="mail-notes">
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

      <MailVerificationPanel
        spec={spec}
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
