import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import FtpConfigForm from "./FtpConfigForm";
import FtpVerificationPanel from "./FtpVerificationPanel";
import {
  ftpDescription,
  sameFtpConfig,
  type FtpConfig,
} from "./ftp-config.ts";

export type FtpWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: FtpConfig;
  applied_config: FtpConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type FtpConnection = {
  base_url: string;
  host: string;
  port: number;
  passive_port_start: number;
  passive_port_end: number;
  masquerade_address: string | null;
  banner: string;
  anonymous_enabled: boolean;
  allow_write: boolean;
  username: string;
  commands: string[];
  notes: string[];
};

export default function FtpWorkspace({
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
  instance: FtpWorkspaceTarget;
  status: ReactNode;
  draft: FtpConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: FtpConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<FtpConnection | null>(null);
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
      !sameFtpConfig(instance.applied_config, instance.config),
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
    void invokeRole<FtpConnection>("ftp_server", "connection")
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
    endpoint?.passive_port_start,
    endpoint?.passive_port_end,
    endpoint?.masquerade_address,
    endpoint?.banner,
    endpoint?.anonymous_enabled,
    endpoint?.allow_write,
    endpoint?.username,
    endpoint?.max_file_bytes,
    endpoint?.max_connections,
  ]);

  return (
    <div className="ftp-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="ftp-server-operations">
          <div className="panel-heading">
            <h2 id="ftp-server-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="ftp-panel-body">
            <p className="ftp-endpoint">
              {endpoint ? (
                <>
                  <code>
                    ftp://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    PASV {endpoint.passive_port_start}-{endpoint.passive_port_end}
                    {" · "}
                    {endpoint.anonymous_enabled ? "匿名只读开启" : "匿名关闭"}
                    {" · "}
                    {endpoint.allow_write ? "隔离写入开启" : "只读"}
                    {" · "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && <p className="field-help">{ftpDescription(endpoint)}</p>}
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
          aria-labelledby="ftp-server-configuration"
        >
          <div className="panel-heading">
            <h2 id="ftp-server-configuration" tabIndex={-1}>
              FTP 服务配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <FtpConfigForm config={draft} onChange={onEdit} disabled={locked} />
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

      <section className="panel" aria-labelledby="ftp-server-connection">
        <div className="panel-heading">
          <h2 id="ftp-server-connection">接入信息</h2>
        </div>
        <div className="ftp-connection">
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
              <p className="ftp-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  PASV{" "}
                  <code>
                    {connection.passive_port_start}-{connection.passive_port_end}
                  </code>{" "}
                  · 用户 <code>{connection.username}</code> ·{" "}
                  {connection.anonymous_enabled ? "匿名只读开启" : "匿名关闭"} ·{" "}
                  {connection.allow_write ? "隔离写入开启" : "只读模式"}
                  {connection.masquerade_address
                    ? ` · NAT 伪装 ${connection.masquerade_address}`
                    : ""}
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="ftp-notes">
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

      <FtpVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
