import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import NtpConfigForm from "./NtpConfigForm";
import NtpVerificationPanel from "./NtpVerificationPanel";
import {
  ntpDescription,
  sameNtpServerConfig,
  type NtpServerConfig,
  type NtpServerSpec,
} from "./ntp-config.ts";

export type NtpWorkspaceTarget = {
  id: string;
  role_id: string;
  status: string;
  enabled: boolean;
  config: NtpServerConfig;
  applied_config: NtpServerConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type NtpConnection = {
  base_url: string;
  host: string;
  port: number;
  profile: string;
  rfc: string;
  stratum: number;
  allow_cidr: string;
  ratelimit_enabled: boolean;
  ref_id: string;
  ref_id_hex: string;
  commands: string[];
  notes: string[];
};

export default function NtpServerWorkspace({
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
  spec: NtpServerSpec;
  instance: NtpWorkspaceTarget;
  status: ReactNode;
  draft: NtpServerConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: NtpServerConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<NtpConnection | null>(null);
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
      !sameNtpServerConfig(instance.applied_config, instance.config),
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
    void invokeRole<NtpConnection>(instance.role_id, "connection")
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
    instance.role_id,
    instance.status,
    instance.container_id,
    endpoint?.bind_ip,
    endpoint?.port,
    endpoint?.stratum,
    endpoint?.allow_cidr,
    endpoint?.ratelimit_enabled,
  ]);

  return (
    <div className="ntp-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby={`ntp-ops-${instance.id}`}>
          <div className="panel-heading">
            <h2 id={`ntp-ops-${instance.id}`} tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="ntp-panel-body">
            <p className="ntp-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {spec.scheme}://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    {spec.rfcLabel} · Stratum {endpoint.stratum} · allow{" "}
                    {endpoint.allow_cidr} ·{" "}
                    {endpoint.ratelimit_enabled ? "限速开" : "限速关"} ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{ntpDescription(spec, endpoint)}</p>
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
          aria-labelledby={`ntp-cfg-${instance.id}`}
        >
          <div className="panel-heading">
            <h2 id={`ntp-cfg-${instance.id}`} tabIndex={-1}>
              {spec.displayName} 配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <NtpConfigForm
              spec={spec}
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

      <section className="panel" aria-labelledby={`ntp-conn-${instance.id}`}>
        <div className="panel-heading">
          <h2 id={`ntp-conn-${instance.id}`}>接入信息</h2>
        </div>
        <div className="ntp-connection">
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
              <p className="ntp-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  {connection.rfc} · Stratum <code>{connection.stratum}</code> ·
                  allow <code>{connection.allow_cidr}</code> · 固定 RefID{" "}
                  <code>{connection.ref_id}</code> ({connection.ref_id_hex})
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="ntp-notes">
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

      <NtpVerificationPanel
        spec={spec}
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
