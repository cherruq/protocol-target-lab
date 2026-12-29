import { guideText } from "../../../framework/protocol-description.ts";
import {
  smtpAuthModeLabels,
  smtpDefaults,
  smtpResponseModeLabels,
  validCredential,
  type SmtpAuthMode,
  type SmtpConfig,
  type SmtpResponseMode,
} from "./smtp-config.ts";

export default function SmtpConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: SmtpConfig;
  onChange: (config: SmtpConfig) => void;
  disabled: boolean;
}) {
  const authEnabled = config.auth_mode !== "none";

  const changeAuthMode = (nextMode: SmtpAuthMode) => {
    const normalize = nextMode === "none";
    onChange({
      ...config,
      auth_mode: nextMode,
      username:
        normalize && !validCredential(config.username)
          ? smtpDefaults.username
          : config.username,
      password:
        normalize && !validCredential(config.password)
          ? smtpDefaults.password
          : config.password,
    });
  };

  return (
    <>
      <div className="smtp-binding-note">
        <strong>协议实现与端点</strong>
        <p>{guideText("smtp.configuration.endpoint")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="smtp-bind">
          绑定 IPv4 地址
          <input
            id="smtp-bind"
            value={config.bind_ip}
            onChange={(event) =>
              onChange({ ...config, bind_ip: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            单播 IPv4；0.0.0.0 表示宿主机全部 IPv4 接口。
          </span>
        </label>
        <label htmlFor="smtp-port">
          SMTP 端口
          <input
            id="smtp-port"
            type="number"
            min="1"
            max="65535"
            step="1"
            value={Number.isFinite(config.port) ? config.port : ""}
            onChange={(event) =>
              onChange({ ...config, port: event.currentTarget.valueAsNumber })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            范围 1～65535（RFC 5321 默认 25；端口 &lt; 1024 自动附加最小 NET_BIND_SERVICE 权限）。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="smtp-hostname">
          SMTP 主机名（Banner / EHLO）
          <input
            id="smtp-hostname"
            value={config.hostname}
            onChange={(event) =>
              onChange({ ...config, hostname: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            用于 220 欢迎横幅与 EHLO 响应（1～253 字符 ASCII DNS 主机名）。
          </span>
        </label>
        <label htmlFor="smtp-response-mode">
          目标响应模式
          <select
            id="smtp-response-mode"
            value={config.response_mode}
            onChange={(event) =>
              onChange({
                ...config,
                response_mode: event.target.value as SmtpResponseMode,
              })
            }
            disabled={disabled}
          >
            {(["accept", "reject_rcpt", "tempfail_data"] as const).map(
              (mode) => (
                <option key={mode} value={mode}>
                  {smtpResponseModeLabels[mode]}
                </option>
              ),
            )}
          </select>
        </label>
      </div>
      <label className="smtp-boolean" htmlFor="smtp-starttls">
        <input
          id="smtp-starttls"
          type="checkbox"
          checked={config.starttls_enabled}
          onChange={(event) =>
            onChange({ ...config, starttls_enabled: event.target.checked })
          }
          disabled={disabled}
        />
        启用 ESMTP STARTTLS 加密升级（共享实验证书 protocol-target-lab.test）
      </label>
      {config.starttls_enabled && (
        <p className="field-help">
          客户端校验 STARTTLS 服务端证书可使用共享实验 CA：{" "}
          <a href="/api/tls/lab.crt" download="lab.crt">
            下载实验 CA 证书（lab.crt）
          </a>
        </p>
      )}
      <div className="field-row">
        <label htmlFor="smtp-auth-mode">
          SMTP AUTH 模式
          <select
            id="smtp-auth-mode"
            value={config.auth_mode}
            onChange={(event) =>
              changeAuthMode(event.target.value as SmtpAuthMode)
            }
            disabled={disabled}
          >
            {(["none", "optional", "required"] as const).map((mode) => (
              <option key={mode} value={mode}>
                {smtpAuthModeLabels[mode]}
              </option>
            ))}
          </select>
        </label>
        <label htmlFor="smtp-username">
          测试用户名（AUTH PLAIN / LOGIN）
          <input
            id="smtp-username"
            value={config.username}
            onChange={(event) =>
              onChange({ ...config, username: event.target.value })
            }
            disabled={disabled || !authEnabled}
            required={authEnabled}
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            1～64 个可见 ASCII 字符；auth_mode 为 optional / required 时生效。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="smtp-password">
          测试口令（日志严格脱敏）
          <input
            id="smtp-password"
            type="password"
            value={config.password}
            onChange={(event) =>
              onChange({ ...config, password: event.target.value })
            }
            disabled={disabled || !authEnabled}
            required={authEnabled}
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            1～64 个可见 ASCII 字符；仅用于实验室 AUTH 测试，永不写入日志。
          </span>
        </label>
        <label htmlFor="smtp-max-message-bytes">
          单封邮件上限（字节）
          <input
            id="smtp-max-message-bytes"
            type="number"
            min="1024"
            max="1048576"
            step="1"
            value={
              Number.isFinite(config.max_message_bytes)
                ? config.max_message_bytes
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                max_message_bytes: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            1024～1048576 字节（默认 65536），同时作为 EHLO SIZE 通告。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="smtp-max-connections">
          最大并发连接数
          <input
            id="smtp-max-connections"
            type="number"
            min="1"
            max="128"
            step="1"
            value={
              Number.isFinite(config.max_connections)
                ? config.max_connections
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                max_connections: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">1～128；超限连接将收到 421 拒绝。</span>
        </label>
      </div>
      <div className="smtp-summary-note">
        <p>{guideText("smtp.runtime.state")}</p>
      </div>
    </>
  );
}
