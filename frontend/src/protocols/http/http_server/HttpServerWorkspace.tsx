import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import ClientTests from "./ClientTests";
import { sameGeneratedConfig, supportedMethods, type Config } from "./config";
import { invokeRole } from "../../../framework/role-api";
import CommandList from "../../../shared/CommandList";

export type HttpWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  config: Config;
  applied_config: Config | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
};

type Connection = {
  base_url: string;
  tls_enabled: boolean;
  certificate_url: string;
  tls_server_name: string;
  paths: string[];
  commands: string[];
};

export default function HttpServerWorkspace({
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
  instance: HttpWorkspaceTarget;
  status: ReactNode;
  draft: Config;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: { kind: "success" | "error"; message: string } | null;
  onEdit: (draft: Config) => void;
  onSave: (event: FormEvent) => void;
  onOperate: (operation: "start" | "stop" | "restart") => void;
  logs: ReactNode;
}) {
  const [connection, setConnection] = useState<Connection | null>(null);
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
    !sameGeneratedConfig(instance.applied_config, instance.config),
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
    void invokeRole<Connection>("http_server", "connection")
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
  ]);

  return (
    <div className="workspace-sections">
      <div className="workspace-primary-row">
        <section className="panel" aria-labelledby="http-server-operations">
          <div className="panel-heading">
            <h2 id="http-server-operations" tabIndex={-1}>
              运行操作
            </h2>
            {status}
          </div>
          <p className="endpoint">
            {endpoint ? (
              <>
                <code>
                  {endpoint.bind_ip}:{endpoint.port}
                </code>
                <span>
                  {endpoint.tls_enabled ? "HTTPS" : "HTTP"} ·{" "}
                  {running ? "当前生效配置" : "下次启动配置"}
                </span>
              </>
            ) : (
              "接入地址待确认"
            )}
          </p>
          <p className="field-help">支持 {supportedMethods.join("、")}。</p>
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
              className={running && pending && !dirty ? "button primary" : "button"}
              disabled={locked}
              onClick={() => onOperate("restart")}
            >
              {busy === "restart" ? "正在重启…" : "重启并应用"}
            </button>
          </div>
          {dirty && <p className="field-help">启动和重启使用上次保存的配置。</p>}
          {instance.error && (
            <p className="inline-error" role="alert">
              {instance.error}
            </p>
          )}
        </section>

        <section
          className="panel config-panel"
          aria-labelledby="http-server-configuration"
        >
          <div className="panel-heading">
            <h2 id="http-server-configuration" tabIndex={-1}>
              配置
            </h2>
            <span className={`draft-label ${dirty ? "dirty" : ""}`}>
              {configLabel}
            </span>
          </div>
          <form onSubmit={onSave}>
            <div className="field-row">
              <label htmlFor="http-bind-ip">
                绑定地址
                <input
                  id="http-bind-ip"
                  value={draft.bind_ip}
                  disabled={locked}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) =>
                    onEdit({ ...draft, bind_ip: event.target.value })
                  }
                />
              </label>
              <label htmlFor="http-port">
                端口
                <input
                  id="http-port"
                  type="number"
                  min={1}
                  max={65535}
                  value={Number.isFinite(draft.port) ? draft.port : ""}
                  disabled={locked}
                  onChange={(event) =>
                    onEdit({ ...draft, port: event.currentTarget.valueAsNumber })
                  }
                />
              </label>
            </div>
            <div className="field-row">
              <label htmlFor="http-response-length">
                响应长度（字节）
                <input
                  id="http-response-length"
                  type="number"
                  min={0}
                  max={1048576}
                  value={
                    Number.isFinite(draft.response_length)
                      ? draft.response_length
                      : ""
                  }
                  disabled={locked}
                  onChange={(event) =>
                    onEdit({
                      ...draft,
                      response_length: event.currentTarget.valueAsNumber,
                    })
                  }
                />
              </label>
              <label htmlFor="http-response-mode">
                响应模式
                <select
                  id="http-response-mode"
                  value={draft.response_mode}
                  disabled={locked}
                  onChange={(event) =>
                    onEdit({
                      ...draft,
                      response_mode: event.target
                        .value as Config["response_mode"],
                    })
                  }
                >
                  <option value="fixed">固定内容</option>
                  <option value="random">每次随机</option>
                </select>
              </label>
            </div>
            <label className="intent-line" htmlFor="http-tls">
              <input
                id="http-tls"
                type="checkbox"
                checked={draft.tls_enabled}
                disabled={locked}
                onChange={(event) =>
                  onEdit({ ...draft, tls_enabled: event.target.checked })
                }
              />
              使用 HTTPS
            </label>
            {feedback && (
              <p
                className={`action-feedback ${feedback.kind}`}
                role={feedback.kind === "error" ? "alert" : "status"}
              >
                {feedback.message}
              </p>
            )}
            <div className="form-footer">
              <p>保存不会改变运行中的服务；重启后应用。</p>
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

      <section
        className="panel connection-panel"
        aria-labelledby="http-server-connection"
      >
        <div className="panel-heading">
          <h2 id="http-server-connection">接入信息</h2>
        </div>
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
          <div className="connection-content">
            <p className="endpoint">
              <code>{connection.base_url}</code>
            </p>
            <p className="field-help">
              响应路径：{connection.paths.join("、")}
            </p>
            {connection.tls_enabled && (
              <p>
                <a href={connection.certificate_url} download="lab.crt">
                  下载公开实验室证书
                </a>{" "}
                · {connection.tls_server_name}
              </p>
            )}
            <CommandList
              className="command-list"
              commands={connection.commands}
            />
          </div>
        )}
      </section>

      {logs}
      <ClientTests
        instance={instance}
        hasUnappliedConfig={dirty || pending}
        operationsLocked={locked}
      />
    </div>
  );
}
