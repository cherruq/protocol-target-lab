import { guideText } from "../../../framework/protocol-description.ts";
import {
  soapDefaults,
  soapResponseModeLabels,
  soapVersionLabels,
  type SoapConfig,
  type SoapResponseMode,
  type SoapVersion,
} from "./soap-config.ts";

export default function SoapConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: SoapConfig;
  onChange: (config: SoapConfig) => void;
  disabled: boolean;
}) {
  const toggleTls = (checked: boolean) => {
    const normalizedTlsPort =
      !checked &&
      (!Number.isInteger(config.tls_port) ||
        config.tls_port < 1 ||
        config.tls_port > 65535)
        ? soapDefaults.tls_port
        : config.tls_port;
    onChange({
      ...config,
      tls_enabled: checked,
      tls_port: normalizedTlsPort,
    });
  };

  return (
    <>
      <div className="soap-binding-note">
        <strong>协议实现与端点</strong>
        <p>{guideText("soap.configuration.protocol")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="soap-bind">
          绑定 IPv4 地址
          <input
            id="soap-bind"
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
        <label htmlFor="soap-port">
          HTTP 端口
          <input
            id="soap-port"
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
            范围 1～65535（默认 8080；端口 &lt; 1024 自动附加最小 NET_BIND_SERVICE 权限）。
          </span>
        </label>
      </div>
      <label className="soap-boolean" htmlFor="soap-tls-enabled">
        <input
          id="soap-tls-enabled"
          type="checkbox"
          checked={config.tls_enabled}
          onChange={(event) => toggleTls(event.target.checked)}
          disabled={disabled}
        />
        启用 HTTPS / TLS 监听（共享实验证书 protocol-target-lab.test）
      </label>
      {config.tls_enabled && (
        <p className="field-help">
          客户端校验服务端证书可使用共享实验 CA：{" "}
          <a href="/api/tls/lab.crt" download="lab.crt">
            下载实验 CA 证书（lab.crt）
          </a>
        </p>
      )}
      <div className="field-row">
        <label htmlFor="soap-tls-port">
          HTTPS 端口
          <input
            id="soap-tls-port"
            type="number"
            min="1"
            max="65535"
            step="1"
            value={Number.isFinite(config.tls_port) ? config.tls_port : ""}
            onChange={(event) =>
              onChange({
                ...config,
                tls_port: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled || !config.tls_enabled}
            required={config.tls_enabled}
          />
          <span className="field-help">
            范围 1～65535（默认 8443）；启用 HTTPS 时须与 HTTP 端口不同。
          </span>
        </label>
        <label htmlFor="soap-service-path">
          SOAP 服务路径
          <input
            id="soap-service-path"
            value={config.service_path}
            onChange={(event) =>
              onChange({ ...config, service_path: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            以 / 开头（默认 /soap）；WSDL 可通过 ?wsdl 或 /wsdl 获取。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="soap-version">
          接受的 SOAP 版本
          <select
            id="soap-version"
            value={config.soap_version}
            onChange={(event) =>
              onChange({
                ...config,
                soap_version: event.target.value as SoapVersion,
              })
            }
            disabled={disabled}
          >
            {(["both", "1.1", "1.2"] as const).map((ver) => (
              <option key={ver} value={ver}>
                {soapVersionLabels[ver]}
              </option>
            ))}
          </select>
        </label>
        <label htmlFor="soap-response-mode">
          目标响应模式
          <select
            id="soap-response-mode"
            value={config.response_mode}
            onChange={(event) =>
              onChange({
                ...config,
                response_mode: event.target.value as SoapResponseMode,
              })
            }
            disabled={disabled}
          >
            {(
              ["normal", "soap_fault", "http_error", "malformed_xml"] as const
            ).map((mode) => (
              <option key={mode} value={mode}>
                {soapResponseModeLabels[mode]}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="soap-connections">
          最大并发连接数
          <input
            id="soap-connections"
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
          <span className="field-help">1～128；HTTP 与 HTTPS 共享并发上限。</span>
        </label>
        <label htmlFor="soap-body-bytes">
          单次请求体上限（字节）
          <input
            id="soap-body-bytes"
            type="number"
            min="1024"
            max="1048576"
            step="1"
            value={
              Number.isFinite(config.max_body_bytes)
                ? config.max_body_bytes
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                max_body_bytes: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">1024～1048576 字节（默认 65536）。</span>
        </label>
      </div>
      <div className="soap-summary-note">
        <p>{guideText("soap.runtime.state")}</p>
      </div>
    </>
  );
}
