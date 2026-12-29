import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import RtcpConfigForm from "./RtcpConfigForm";
import RtcpVerificationPanel from "./RtcpVerificationPanel";
import {
  rtcpDescription,
  sameRtcpConfig,
  type RtcpConfig,
} from "./rtcp-config.ts";

export type RtcpWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: RtcpConfig;
  applied_config: RtcpConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type RtcpConnection = {
  base_url: string;
  host: string;
  port: number;
  max_packet_size: number;
  packet_profile: "sr-sdes";
  rtcp_reply_expected: boolean;
  commands: string[];
  notes: string[];
};

export default function RtcpWorkspace({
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
  instance: RtcpWorkspaceTarget;
  status: ReactNode;
  draft: RtcpConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: RtcpConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<RtcpConnection | null>(null);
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
      !sameRtcpConfig(instance.applied_config, instance.config),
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
    void invokeRole<RtcpConnection>("rtcp_receiver", "connection")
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
    endpoint?.max_packet_size,
    endpoint?.packet_profile,
  ]);

  return (
    <div className="rtcp-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="rtcp-receiver-operations">
          <div className="panel-heading">
            <h2 id="rtcp-receiver-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="rtcp-panel-body">
            <p className="rtcp-endpoint">
              {endpoint ? (
                <>
                  <code>
                    udp://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    RTCPv2 · SR+SDES（{endpoint.packet_profile}）·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{rtcpDescription(endpoint)}</p>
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
          aria-labelledby="rtcp-receiver-configuration"
        >
          <div className="panel-heading">
            <h2 id="rtcp-receiver-configuration" tabIndex={-1}>
              RTCP 接收端配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <RtcpConfigForm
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
              <p>保存不会改变运行中的服务；重启后生效。</p>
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

      <section className="panel" aria-labelledby="rtcp-receiver-connection">
        <div className="panel-heading">
          <h2 id="rtcp-receiver-connection">接入与接收观察</h2>
        </div>
        <div className="rtcp-connection">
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
              <p className="rtcp-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  固定 profile {connection.packet_profile} · 最大数据报{" "}
                  {connection.max_packet_size.toLocaleString()} 字节 ·{" "}
                  {connection.rtcp_reply_expected
                    ? "预期 RTCP 应答"
                    : "不发送 RR / ACK"}
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="rtcp-notes">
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

      <RtcpVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
