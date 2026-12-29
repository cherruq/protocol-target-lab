import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  normalizeTlsToggle,
  validPort,
  type MailConfig,
  type MailSpec,
} from "./mail-config.ts";

type NumericField = "port" | "tls_port" | "max_connections";

export default function MailConfigForm({
  spec,
  config,
  savedTlsPort,
  onChange,
  disabled,
}: {
  spec: MailSpec;
  config: MailConfig;
  savedTlsPort?: number;
  onChange: (config: MailConfig) => void;
  disabled: boolean;
}) {
  const [numericDrafts, setNumericDrafts] = useState<Record<string, string>>(
    {},
  );
  const idPrefix = `mail-${spec.profile}`;

  function numericValue(key: NumericField): string {
    if (Object.hasOwn(numericDrafts, key)) return numericDrafts[key];
    return Number.isInteger(config[key]) ? String(config[key]) : "";
  }

  function onNumericChange(key: NumericField, raw: string) {
    setNumericDrafts((prev) => ({ ...prev, [key]: raw }));
    const trimmed = raw.trim();
    if (/^\d+$/.test(trimmed)) {
      onChange({ ...config, [key]: Number(trimmed) });
    } else {
      onChange({ ...config, [key]: Number.NaN });
    }
  }

  function onNumericBlur(key: NumericField) {
    setNumericDrafts((prev) => {
      if (!Object.hasOwn(prev, key)) return prev;
      const trimmed = prev[key].trim();
      if (!/^\d+$/.test(trimmed)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  }

  function onToggleTls(checked: boolean) {
    const next = normalizeTlsToggle(
      config,
      checked,
      spec.defaultTlsPort,
      savedTlsPort,
    );
    if (!checked && !validPort(config.tls_port)) {
      setNumericDrafts((prev) => {
        if (!Object.hasOwn(prev, "tls_port")) return prev;
        const copy = { ...prev };
        delete copy.tls_port;
        return copy;
      });
    }
    onChange(next);
  }

  return (
    <>
      <div className="mail-binding-note">
        <strong>协议实现与端点（{spec.rfcLabel}）</strong>
        <p>{guideText(spec.overviewGuideId)}</p>
      </div>

      <div className="field-row">
        <label htmlFor={`${idPrefix}-bind-ip`}>
          绑定 IPv4 地址
          <input
            id={`${idPrefix}-bind-ip`}
            type="text"
            value={config.bind_ip}
            onChange={(event) =>
              onChange({ ...config, bind_ip: event.target.value })
            }
            disabled={disabled}
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            单播 IPv4 地址；0.0.0.0 表示宿主机全部 IPv4 接口。
          </span>
        </label>

        <label htmlFor={`${idPrefix}-port`}>
          明文监听端口（{spec.scheme.toUpperCase()}）
          <input
            id={`${idPrefix}-port`}
            type="text"
            inputMode="numeric"
            value={numericValue("port")}
            onChange={(event) => onNumericChange("port", event.target.value)}
            onBlur={() => onNumericBlur("port")}
            disabled={disabled}
            autoComplete="off"
          />
          <span className="field-help">
            范围 1～65535（{spec.rfcLabel} 默认 {spec.defaultPort}；端口 &lt; 1024 自动附加 NET_BIND_SERVICE）。
          </span>
        </label>
      </div>

      <label className="mail-checkbox" htmlFor={`${idPrefix}-tls-enabled`}>
        <input
          id={`${idPrefix}-tls-enabled`}
          type="checkbox"
          checked={config.tls_enabled}
          onChange={(event) => onToggleTls(event.target.checked)}
          disabled={disabled}
        />
        启用 TLS（同时开启端口 {Number.isInteger(config.port) ? config.port : spec.defaultPort} 上的显式{" "}
        {spec.starttlsCommand} 与独立端口上的隐式{" "}
        {spec.tlsScheme.toUpperCase()}）
      </label>

      {config.tls_enabled && (
        <p className="field-help">
          客户端校验服务端证书可使用共享实验 CA（CN/SAN: protocol-target-lab.test）：{" "}
          <a href="/api/tls/lab.crt" download="lab.crt">
            下载实验 CA 证书（lab.crt）
          </a>
        </p>
      )}

      <div className="field-row">
        <label htmlFor={`${idPrefix}-tls-port`}>
          隐式 TLS 端口（{spec.tlsScheme.toUpperCase()}）
          <input
            id={`${idPrefix}-tls-port`}
            type="text"
            inputMode="numeric"
            value={numericValue("tls_port")}
            onChange={(event) => onNumericChange("tls_port", event.target.value)}
            onBlur={() => onNumericBlur("tls_port")}
            disabled={disabled || !config.tls_enabled}
            autoComplete="off"
          />
          <span className="field-help">
            范围 1～65535（默认 {spec.defaultTlsPort}；启用 TLS 时须与明文端口不同）。
          </span>
        </label>

        <label htmlFor={`${idPrefix}-max-connections`}>
          最大并发连接数
          <input
            id={`${idPrefix}-max-connections`}
            type="text"
            inputMode="numeric"
            value={numericValue("max_connections")}
            onChange={(event) =>
              onNumericChange("max_connections", event.target.value)
            }
            onBlur={() => onNumericBlur("max_connections")}
            disabled={disabled}
            autoComplete="off"
          />
          <span className="field-help">
            1～128；写入 Dovecot mail_max_userip_connections 与 login process_limit。
          </span>
        </label>
      </div>

      <div className="field-row">
        <label htmlFor={`${idPrefix}-username`}>
          测试账号（username）
          <input
            id={`${idPrefix}-username`}
            type="text"
            value={config.username}
            onChange={(event) =>
              onChange({ ...config, username: event.target.value })
            }
            disabled={disabled}
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            以字母或数字开头，长度 1～64 字符（其余可含 .、_、-），对应容器内隔离 passwd-file 账号。
          </span>
        </label>

        <label htmlFor={`${idPrefix}-password`}>
          测试口令（日志与报告脱敏）
          <input
            id={`${idPrefix}-password`}
            type="password"
            value={config.password}
            onChange={(event) =>
              onChange({ ...config, password: event.target.value })
            }
            disabled={disabled}
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            1～64 个可见 ASCII 字符（不含冒号 ':' 与空白），永不输出到日志或接入信息。
          </span>
        </label>
      </div>

      <label
        className="mail-checkbox"
        htmlFor={`${idPrefix}-allow-mailbox-write`}
      >
        <input
          id={`${idPrefix}-allow-mailbox-write`}
          type="checkbox"
          checked={config.allow_mailbox_write}
          onChange={(event) =>
            onChange({ ...config, allow_mailbox_write: event.target.checked })
          }
          disabled={disabled}
        />
        允许邮箱写操作（关闭时为只读 Maildir + ACL，启用后允许临时写入并在容器重启时重置）
      </label>

      <div className="mail-summary-note">
        <p>{guideText("mail.common.runtime")}</p>
      </div>
    </>
  );
}
