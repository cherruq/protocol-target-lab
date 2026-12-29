import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import MqttSnConfigForm from "./MqttSnConfigForm";
import MqttSnVerificationPanel from "./MqttSnVerificationPanel";
import {
  mqttSnDescription,
  sameMqttSnConfig,
  type MqttSnConfig,
} from "./mqtt-sn-config.ts";

export type MqttSnWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: MqttSnConfig;
  applied_config: MqttSnConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type MqttSnConnection = {
  base_url: string;
  host: string;
  port: number;
  discovery_group: string;
  discovery_port: number;
  gateway_id: number;
  broker: {
    host: string;
    port: number;
    scope: string;
  };
  commands: string[];
  notes: string[];
};

export default function MqttSnWorkspace({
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
  instance: MqttSnWorkspaceTarget;
  status: ReactNode;
  draft: MqttSnConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: MqttSnConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<MqttSnConnection | null>(null);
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
      !sameMqttSnConfig(instance.applied_config, instance.config),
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
    void invokeRole<MqttSnConnection>("mqtt_sn_gateway", "connection")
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
    endpoint?.port,
    endpoint?.discovery_group,
    endpoint?.discovery_port,
    endpoint?.gateway_id,
    endpoint?.broker_port,
  ]);

  return (
    <div className="mqtt-sn-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="mqtt-sn-gateway-operations">
          <div className="panel-heading">
            <h2 id="mqtt-sn-gateway-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="mqtt-sn-panel-body">
            <p className="mqtt-sn-endpoint">
              {endpoint ? (
                <>
                  <code>
                    udp://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    Paho MQTT-SN 1.5.1（含容量保护）+ 私有 Mosquitto 2.0.18 ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{mqttSnDescription(endpoint)}</p>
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
          aria-labelledby="mqtt-sn-gateway-configuration"
        >
          <div className="panel-heading">
            <h2 id="mqtt-sn-gateway-configuration" tabIndex={-1}>
              网关发现与预定义主题
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <MqttSnConfigForm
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
              <p>保存只修改草稿配置；显式启动或重启后应用新的端口与主题映射。</p>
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

      <section className="panel" aria-labelledby="mqtt-sn-gateway-connection">
        <div className="panel-heading">
          <h2 id="mqtt-sn-gateway-connection">接入信息</h2>
        </div>
        <div className="mqtt-sn-connection">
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
              <p className="mqtt-sn-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  主 UDP <code>{connection.host}:{connection.port}</code> ·
                  发现组播{" "}
                  <code>
                    {connection.discovery_group}:{connection.discovery_port}
                  </code>{" "}
                  · 网关 ID <code>{connection.gateway_id}</code> · 私有 Broker{" "}
                  <code>
                    {connection.broker.host}:{connection.broker.port}
                  </code>
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="mqtt-sn-notes">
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

      <MqttSnVerificationPanel
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
