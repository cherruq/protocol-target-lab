import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";
import ModbusConfigForm from "./ModbusConfigForm";
import ModbusVerificationPanel from "./ModbusVerificationPanel";
import {
  modbusDescription,
  sameModbusServerConfig,
  type ModbusServerConfig,
  type ModbusServerSpec,
} from "./modbus-config.ts";

export type ModbusWorkspaceTarget = {
  id: string;
  role_id: string;
  status: string;
  enabled: boolean;
  config: ModbusServerConfig;
  applied_config: ModbusServerConfig | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type ModbusConnection = {
  base_url: string;
  host: string;
  port: number;
  framer: string;
  transport: string;
  unit_id: number;
  allow_write: boolean;
  holding_register_seed: number[];
  max_connections: number;
  response_mode: string;
  serial_symlink?: string | null;
  commands: string[];
  notes: string[];
};

export default function ModbusServerWorkspace({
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
  spec: ModbusServerSpec;
  instance: ModbusWorkspaceTarget;
  status: ReactNode;
  draft: ModbusServerConfig;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: ModbusServerConfig) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<ModbusConnection | null>(null);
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
      !sameModbusServerConfig(instance.applied_config, instance.config),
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

  const seedSignature = endpoint?.holding_register_seed.join(",") ?? "";

  useEffect(() => {
    let disposed = false;
    setConnection(null);
    setConnectionError("");
    if (!endpoint) return;
    void invokeRole<ModbusConnection>(instance.role_id, "connection")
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
    endpoint?.unit_id,
    endpoint?.allow_write,
    endpoint?.max_connections,
    endpoint?.response_mode,
    seedSignature,
  ]);

  return (
    <div className="modbus-workspace">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby={`modbus-ops-${instance.id}`}>
          <div className="panel-heading">
            <h2 id={`modbus-ops-${instance.id}`} tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <div className="modbus-panel-body">
            <p className="modbus-endpoint">
              {endpoint ? (
                <>
                  <code>
                    {spec.scheme}://{endpoint.bind_ip}:{endpoint.port}
                  </code>
                  <span>
                    成帧 {spec.framer.toUpperCase()} · 站号 {endpoint.unit_id} ·{" "}
                    {endpoint.allow_write ? "可写" : "只读"} ·{" "}
                    {endpoint.response_mode} ·{" "}
                    {running ? "当前生效配置" : "下次启动配置"}
                  </span>
                </>
              ) : (
                "接入地址待确认"
              )}
            </p>
            {endpoint && (
              <p className="field-help">{modbusDescription(spec, endpoint)}</p>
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
          aria-labelledby={`modbus-cfg-${instance.id}`}
        >
          <div className="panel-heading">
            <h2 id={`modbus-cfg-${instance.id}`} tabIndex={-1}>
              {spec.displayName} 配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave} noValidate>
            <ModbusConfigForm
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

      <section className="panel" aria-labelledby={`modbus-conn-${instance.id}`}>
        <div className="panel-heading">
          <h2 id={`modbus-conn-${instance.id}`}>接入信息</h2>
        </div>
        <div className="modbus-connection">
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
              <p className="modbus-endpoint">
                <code>{connection.base_url}</code>
                <span>
                  {connection.transport} · 站号 <code>{connection.unit_id}</code>{" "}
                  · 响应模式 <code>{connection.response_mode}</code>
                  {connection.serial_symlink && (
                    <>
                      {" "}
                      · 本地 PTY <code>{connection.serial_symlink}</code>
                    </>
                  )}
                </span>
              </p>
              <CommandList commands={connection.commands} />
              {connection.notes.length > 0 && (
                <ul className="modbus-notes">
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

      <ModbusVerificationPanel
        spec={spec}
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
