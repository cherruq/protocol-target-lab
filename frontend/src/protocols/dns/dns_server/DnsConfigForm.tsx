import { guideText } from "../../../framework/protocol-description.ts";
import type { DnsConfig, DnsRecord } from "./dns-config.ts";

export default function DnsConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: DnsConfig;
  onChange: (config: DnsConfig) => void;
  disabled: boolean;
}) {
  const tlsEnabled = Boolean(config.tls_enabled);
  const tlsPort = config.tls_port ?? 1853;
  const responseProfile = config.response_profile ?? "standard";
  const fixtureSet = config.fixture_set ?? "final";

  function updateRecord(index: number, patch: Partial<DnsRecord>) {
    onChange({
      ...config,
      records: config.records.map((entry, idx) =>
        idx === index ? { ...entry, ...patch } : entry,
      ),
    });
  }

  return (
    <div className="dns-config-fields">
      <div className="field-row">
        <label htmlFor="dns-bind">
          绑定地址
          <input
            id="dns-bind"
            value={config.bind_ip}
            onChange={(event) =>
              onChange({ ...config, bind_ip: event.target.value })
            }
            disabled={disabled}
            required
            spellCheck={false}
          />
          <span className="field-help">0.0.0.0 表示宿主机全部 IPv4 接口。</span>
        </label>
        <label htmlFor="dns-port">
          DNS 端口
          <input
            id="dns-port"
            type="number"
            min="1"
            max="65535"
            value={Number.isFinite(config.port) ? config.port : ""}
            onChange={(event) =>
              onChange({ ...config, port: event.currentTarget.valueAsNumber })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">UDP 与 TCP 共用，默认 15353（1～65535）。</span>
        </label>
      </div>

      <fieldset className="dns-transports" disabled={disabled}>
        <legend>启用传输</legend>
        <label>
          <input
            type="checkbox"
            checked={config.udp_enabled}
            onChange={(event) =>
              onChange({ ...config, udp_enabled: event.target.checked })
            }
          />
          UDP
        </label>
        <label>
          <input
            type="checkbox"
            checked={config.tcp_enabled}
            onChange={(event) =>
              onChange({ ...config, tcp_enabled: event.target.checked })
            }
          />
          TCP
        </label>
        <label>
          <input
            type="checkbox"
            checked={tlsEnabled}
            onChange={(event) =>
              onChange({
                ...config,
                tls_enabled: event.target.checked,
                tls_port:
                  typeof config.tls_port === "number" &&
                  Number.isInteger(config.tls_port) &&
                  config.tls_port >= 1 &&
                  config.tls_port <= 65535
                    ? config.tls_port
                    : 1853,
              })
            }
          />
          TLS（DNS over TLS）
        </label>
      </fieldset>

      <div className="field-row">
        <label htmlFor="dns-tls-port">
          TLS 端口
          <input
            id="dns-tls-port"
            type="number"
            min="1"
            max="65535"
            value={Number.isFinite(tlsPort) ? tlsPort : ""}
            disabled={disabled || !tlsEnabled}
            onChange={(event) =>
              onChange({
                ...config,
                tls_port: event.currentTarget.valueAsNumber,
              })
            }
            required={tlsEnabled}
          />
          <span className="field-help">
            默认 1853；启用 TCP 时两者端口必须不同。{" "}
            <a href="/api/tls/lab.crt" download="lab.crt">
              下载实验室证书 lab.crt
            </a>
          </span>
        </label>
        <label htmlFor="dns-response-profile">
          响应模式
          <select
            id="dns-response-profile"
            value={responseProfile}
            disabled={disabled}
            onChange={(event) =>
              onChange({
                ...config,
                response_profile: event.target.value as
                  | "standard"
                  | "legacy-fixtures",
                fixture_set: fixtureSet,
              })
            }
          >
            <option value="standard">标准 DNS（dnsmasq 2.90）</option>
            <option value="legacy-fixtures">固定场景回放（legacy-fixtures）</option>
          </select>
        </label>
      </div>

      {responseProfile === "legacy-fixtures" && (
        <div className="dns-fixture-box">
          <label htmlFor="dns-fixture-set">
            固定场景集
            <select
              id="dns-fixture-set"
              value={fixtureSet}
              disabled={disabled}
              onChange={(event) =>
                onChange({
                  ...config,
                  fixture_set: event.target.value as
                    | "final"
                    | "short"
                    | "wrong-id",
                })
              }
            >
              <option value="final">final（35 UDP + 20 TCP/TLS 流场景）</option>
              <option value="short">short（仅 UDP）</option>
              <option value="wrong-id">wrong-id（仅 UDP）</option>
            </select>
          </label>
          <p className="field-help">
            精确匹配预设请求字节并回放报文（含畸形、截断、静默及受控 NOTIFY / UPDATE / DSO 响应）；short / wrong-id 仅支持 UDP，切换场景集不会自动关闭其他传输。下方记录保留给标准模式。
          </p>
        </div>
      )}

      <p className="field-help">
        {guideText("dns.configuration.transports_and_ports")}
      </p>

      <div className="dns-record-heading">
        <h3>静态 A / AAAA 记录</h3>
        <span>{config.records.length} / 32 条</span>
      </div>
      <p className="field-help">
        {guideText("dns.configuration.profiles_and_records")}
      </p>

      <div className="dns-records">
        {config.records.map((entry, index) => (
          <fieldset className="dns-record" key={index} disabled={disabled}>
            <legend>记录 #{index + 1}</legend>
            <label htmlFor={`dns-name-${index}`}>
              域名
              <input
                id={`dns-name-${index}`}
                value={entry.name}
                onChange={(event) =>
                  updateRecord(index, { name: event.target.value })
                }
                required
                maxLength={254}
                spellCheck={false}
                autoComplete="off"
              />
            </label>
            <div className="field-row">
              <label htmlFor={`dns-type-${index}`}>
                记录类型
                <select
                  id={`dns-type-${index}`}
                  value={entry.record_type}
                  onChange={(event) =>
                    updateRecord(index, {
                      record_type: event.target.value as DnsRecord["record_type"],
                    })
                  }
                >
                  <option value="A">A</option>
                  <option value="AAAA">AAAA</option>
                </select>
              </label>
              <label htmlFor={`dns-ttl-${index}`}>
                TTL（秒，0～86400）
                <input
                  id={`dns-ttl-${index}`}
                  type="number"
                  min="0"
                  max="86400"
                  step="1"
                  value={Number.isFinite(entry.ttl) ? entry.ttl : ""}
                  onChange={(event) =>
                    updateRecord(index, {
                      ttl: event.currentTarget.valueAsNumber,
                    })
                  }
                  required
                />
              </label>
            </div>
            <label htmlFor={`dns-value-${index}`}>
              {entry.record_type === "A" ? "IPv4 地址" : "IPv6 地址"}
              <input
                id={`dns-value-${index}`}
                value={entry.value}
                onChange={(event) =>
                  updateRecord(index, { value: event.target.value })
                }
                required
                spellCheck={false}
                autoComplete="off"
              />
            </label>
            <button
              className="button dns-remove"
              type="button"
              onClick={() =>
                onChange({
                  ...config,
                  records: config.records.filter((_, idx) => idx !== index),
                })
              }
              disabled={disabled || config.records.length <= 1}
            >
              移除此记录
            </button>
          </fieldset>
        ))}
      </div>

      <div className="dns-record-actions">
        <button
          className="button"
          type="button"
          disabled={disabled || config.records.length >= 32}
          onClick={() =>
            onChange({
              ...config,
              records: [
                ...config.records,
                { name: "", record_type: "A", value: "", ttl: 60 },
              ],
            })
          }
        >
          添加 DNS 记录
        </button>
      </div>
    </div>
  );
}
