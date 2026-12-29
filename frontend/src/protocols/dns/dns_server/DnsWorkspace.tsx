import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import DnsConfigForm from "./DnsConfigForm";
import DnsVerificationPanel from "./DnsVerificationPanel";
import {
  dnsConnectionCommands,
  dnsDescription,
  sameDnsConfig,
  type DnsConfig,
  type DnsRecord,
} from "./dns-config.ts";

export type DnsWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: DnsConfig;
  applied_config: DnsConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type DnsConnection = {
  base_url: string;
  host: string;
  port: number;
  tls_port: number;
  tls_enabled: boolean;
  certificate_url: string;
  tls_server_name: string;
  response_profile: string;
  fixture_set?: string;
  transports: string[];
  records: DnsRecord[];
  commands: string[];
};

export default function DnsWorkspace({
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
  instance: DnsWorkspaceTarget;
  status: ReactNode;
  draft: DnsConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: DnsConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<DnsConnection | null>(null);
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
      !sameDnsConfig(instance.applied_config, instance.config),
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
    void invokeRole<DnsConnection>("dns_server", "connection")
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

  const commands =
    connection?.commands ?? (endpoint ? dnsConnectionCommands(endpoint) : []);

  return (
    <div className="dns-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="dns-server-operations">
          <div className="panel-heading">
            <h2 id="dns-server-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="dns-panel-body">
            <p className="dns-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {!endpoint.udp_enabled && !endpoint.tcp_enabled
                      ? `tls://${endpoint.bind_ip}:${endpoint.tls_port ?? 1853}`
                      : `dns://${endpoint.bind_ip}:${endpoint.port}`}
                  </code>
                  <span>
                    dnsmasq 2.90 · {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{dnsDescription(endpoint)}</p>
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
          aria-labelledby="dns-server-configuration"
        >
          <div className="panel-heading">
            <h2 id="dns-server-configuration" tabIndex={-1}>
              DNS 监听与静态记录
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <DnsConfigForm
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
              <p>保存只修改草稿配置；显式启动或重启后应用新的监听与记录设置。</p>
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

      <section className="panel" aria-labelledby="dns-server-connection">
        <div className="panel-heading">
          <h2 id="dns-server-connection">接入信息</h2>
        </div>
        <div className="dns-connection">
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
              <p className="dns-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  启用传输：{connection.transports.join(" / ")} · 模式：
                  {connection.response_profile === "legacy-fixtures"
                    ? `固定场景（${connection.fixture_set ?? "final"}）`
                    : "标准 DNS"}
                  {connection.tls_enabled && (
                    <>
                      {" "}
                      · DNS over TLS 端口 <code>{connection.tls_port}</code>（证书名{" "}
                      <code>{connection.tls_server_name}</code>，
                      <a href={connection.certificate_url} download="lab.crt">
                        下载 lab.crt
                      </a>
                      ）
                    </>
                  )}
                </span>
              </p>
              {commands.length > 0 && (
                <CommandList commands={commands} />
              )}
              {connection.response_profile !== "legacy-fixtures" &&
                connection.records.length > 0 && (
                  <div className="dns-applied-section">
                    <h3>当前静态记录（{connection.records.length}）</h3>
                    <ul className="dns-applied-records">
                      {connection.records.map((entry, idx) => (
                        <li key={`${entry.name}-${entry.record_type}-${entry.value}-${idx}`}>
                          <code>
                            {entry.name} {entry.record_type} {entry.value}
                          </code>
                          <span>TTL {entry.ttl} 秒</span>
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
            </>
          )}
        </div>
      </section>

      {logs}

      <DnsVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
