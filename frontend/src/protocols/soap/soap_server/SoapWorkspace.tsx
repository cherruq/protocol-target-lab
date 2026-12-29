import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import SoapConfigForm from "./SoapConfigForm";
import SoapVerificationPanel from "./SoapVerificationPanel";
import {
  sameSoapConfig,
  soapDescription,
  type SoapConfig,
} from "./soap-config.ts";

export type SoapWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: SoapConfig;
  applied_config: SoapConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type SoapConnection = {
  base_url: string;
  wsdl_url: string;
  tls_url: string | null;
  host: string;
  port: number;
  tls_enabled: boolean;
  tls_port: number | null;
  service_path: string;
  soap_version: string;
  response_mode: string;
  commands: string[];
  notes: string[];
};

export default function SoapWorkspace({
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
  instance: SoapWorkspaceTarget;
  status: ReactNode;
  draft: SoapConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: SoapConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<SoapConnection | null>(null);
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
      !sameSoapConfig(instance.applied_config, instance.config),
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
    void invokeRole<SoapConnection>("soap_server", "connection")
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
    endpoint?.tls_enabled,
    endpoint?.tls_port,
    endpoint?.service_path,
    endpoint?.soap_version,
    endpoint?.response_mode,
  ]);

  return (
    <div className="soap-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="soap-server-operations">
          <div className="panel-heading">
            <h2 id="soap-server-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="soap-panel-body">
            <p className="soap-endpoint">
              {endpoint ? (
                <>
                  <code>
                    http://{endpoint.bind_ip}:{endpoint.port}
                    {endpoint.service_path}
                  </code>
                  {endpoint.tls_enabled && (
                    <code>
                      https://{endpoint.bind_ip}:{endpoint.tls_port}
                      {endpoint.service_path}
                    </code>
                  )}
                  <span>
                    SOAP {endpoint.soap_version} · {endpoint.response_mode} ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{soapDescription(endpoint)}</p>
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
          aria-labelledby="soap-server-configuration"
        >
          <div className="panel-heading">
            <h2 id="soap-server-configuration" tabIndex={-1}>
              SOAP 服务配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <SoapConfigForm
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

      <section className="panel" aria-labelledby="soap-server-connection">
        <div className="panel-heading">
          <h2 id="soap-server-connection">接入信息</h2>
        </div>
        <div className="soap-connection">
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
              <p className="soap-endpoint">
                <code>{connection.base_url}</code>
                <code>{connection.wsdl_url}</code>
                {connection.tls_url && <code>{connection.tls_url}</code>}
                <span>
                  SOAP 版本 {connection.soap_version} · 响应模式{" "}
                  <code>{connection.response_mode}</code>
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="soap-notes">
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

      <SoapVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
