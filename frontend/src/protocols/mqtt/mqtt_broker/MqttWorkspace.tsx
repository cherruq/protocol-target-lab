import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import MqttConfigForm from "./MqttConfigForm";
import MqttVerificationPanel from "./MqttVerificationPanel";
import {
  mqttDescription,
  sameMqttConfig,
  type MqttConfig,
} from "./mqtt-config.ts";

export type MqttWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: MqttConfig;
  applied_config: MqttConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type MqttConnection = {
  base_url: string;
  host: string;
  port: number;
  max_connections: number;
  max_packet_size: number;
  versions: string[];
  qos: number[];
  commands: string[];
  notes: string[];
};

export default function MqttWorkspace({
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
  instance: MqttWorkspaceTarget;
  status: ReactNode;
  draft: MqttConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: MqttConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<MqttConnection | null>(null);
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
      !sameMqttConfig(instance.applied_config, instance.config),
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
    void invokeRole<MqttConnection>("mqtt_broker", "connection")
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
    endpoint?.max_connections,
    endpoint?.max_packet_size,
  ]);

  return (
    <div className="mqtt-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="mqtt-broker-operations">
          <div className="panel-heading">
            <h2 id="mqtt-broker-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="mqtt-panel-body">
            <p className="mqtt-endpoint">
              {endpoint ? (
                <>
                  <code>
                    mqtt://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    Mosquitto 2.0.18 + full-packet-size-v1 · 匿名 TCP ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{mqttDescription(endpoint)}</p>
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
          aria-labelledby="mqtt-broker-configuration"
        >
          <div className="panel-heading">
            <h2 id="mqtt-broker-configuration" tabIndex={-1}>
              监听与容量限制
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <MqttConfigForm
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
              <p>保存只修改草稿配置；显式启动或重启后应用新的连接数与报文限制。</p>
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

      <section className="panel" aria-labelledby="mqtt-broker-connection">
        <div className="panel-heading">
          <h2 id="mqtt-broker-connection">接入信息</h2>
        </div>
        <div className="mqtt-connection">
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
              <p className="mqtt-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  支持版本{" "}
                  <code>{connection.versions.map((v) => `MQTT ${v}`).join(" / ")}</code>{" "}
                  · QoS <code>{connection.qos.join(" / ")}</code> · 最大连接数{" "}
                  <code>{connection.max_connections}</code> · 最大报文{" "}
                  <code>{connection.max_packet_size.toLocaleString()}</code> 字节
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="mqtt-notes">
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

      <MqttVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
