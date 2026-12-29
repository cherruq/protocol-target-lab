import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import DicomConfigForm from "./DicomConfigForm";
import DicomVerificationPanel from "./DicomVerificationPanel";
import {
  dicomDescription,
  sameDicomConfig,
  type DicomConfig,
} from "./dicom-config.ts";

export type DicomWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: DicomConfig;
  applied_config: DicomConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type DicomConnection = {
  base_url: string;
  host: string;
  port: number;
  ae_title: string;
  require_called_ae: boolean;
  tls_enabled: boolean;
  maximum_associations: number;
  maximum_pdu_size: number;
  max_dataset_bytes: number;
  response_mode: string;
  commands: string[];
  notes: string[];
};

export default function DicomWorkspace({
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
  instance: DicomWorkspaceTarget;
  status: ReactNode;
  draft: DicomConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: DicomConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<DicomConnection | null>(null);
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
      !sameDicomConfig(instance.applied_config, instance.config),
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
    void invokeRole<DicomConnection>("dicom_scp", "connection")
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
    endpoint?.ae_title,
    endpoint?.require_called_ae,
    endpoint?.tls_enabled,
    endpoint?.maximum_associations,
    endpoint?.maximum_pdu_size,
    endpoint?.max_dataset_bytes,
    endpoint?.response_mode,
  ]);

  return (
    <div className="dicom-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="dicom-scp-operations">
          <div className="panel-heading">
            <h2 id="dicom-scp-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="dicom-panel-body">
            <p className="dicom-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {endpoint.tls_enabled ? "dicom+tls" : "dicom"}://
                    {endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    AE {endpoint.ae_title} ·{" "}
                    {endpoint.tls_enabled ? "TLS 1.2+" : "Plain TCP"} ·{" "}
                    {endpoint.require_called_ae
                      ? "严格 Called AE"
                      : "任意 Called AE"}{" "}
                    · {endpoint.response_mode} ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{dicomDescription(endpoint)}</p>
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
          aria-labelledby="dicom-scp-configuration"
        >
          <div className="panel-heading">
            <h2 id="dicom-scp-configuration" tabIndex={-1}>
              DICOM SCP 配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <DicomConfigForm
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

      <section className="panel" aria-labelledby="dicom-scp-connection">
        <div className="panel-heading">
          <h2 id="dicom-scp-connection">接入信息</h2>
        </div>
        <div className="dicom-connection">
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
              <p className="dicom-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  AE Title <code>{connection.ae_title}</code> ·{" "}
                  {connection.tls_enabled ? "TLS 1.2+ 开启" : "纯明文 TCP"} ·{" "}
                  {connection.require_called_ae
                    ? "严格校验 Called AE"
                    : "接受任意 Called AE"}{" "}
                  · 响应模式 <code>{connection.response_mode}</code>
                </span>
              </p>
              {connection.tls_enabled && (
                <p className="field-help">
                  TLS 校验可使用共享实验 CA：{" "}
                  <a href="/api/tls/lab.crt" download="lab.crt">
                    下载实验 CA 证书（lab.crt）
                  </a>
                </p>
              )}
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="dicom-notes">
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

      <DicomVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
