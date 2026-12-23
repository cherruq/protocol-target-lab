import { useEffect, useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  dlt645FixtureDefaults,
  type Dlt645Config,
  type Dlt645Security,
} from "./dlt645-config.ts";

export default function Dlt645ConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: Dlt645Config;
  onChange: (config: Dlt645Config) => void;
  disabled: boolean;
}) {
  const security = config.security;
  const [securityOpen, setSecurityOpen] = useState(
    security.mode === "fixture",
  );
  useEffect(() => {
    if (security.mode === "fixture") {
      setSecurityOpen(true);
    }
  }, [security.mode]);
  const updateFixture = (
    key: Exclude<keyof Extract<Dlt645Security, { mode: "fixture" }>, "mode">,
    value: string,
  ) => {
    if (security.mode === "fixture") {
      onChange({ ...config, security: { ...security, [key]: value } });
    }
  };

  return (
    <>
      <div className="dlt645-binding-note">
        <strong>固定线格式</strong>
        <p>{guideText("dlt645.configuration.profile")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="dlt645-bind">
          绑定 IPv4 地址
          <input
            id="dlt645-bind"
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
        <label htmlFor="dlt645-port">
          TCP 端口
          <input
            id="dlt645-port"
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
        </label>
      </div>
      <label htmlFor="dlt645-address">
        表地址启动初值
        <input
          id="dlt645-address"
          value={config.meter_address}
          onChange={(event) =>
            onChange({ ...config, meter_address: event.target.value })
          }
          disabled={disabled}
          required
          inputMode="numeric"
          autoComplete="off"
          spellCheck={false}
        />
        <span className="field-help">
          恰好 12 位 ASCII 十进制数字，保留前导 0；禁止广播地址 999999999999。
        </span>
      </label>
      <div className="field-row">
        <label htmlFor="dlt645-energy">
          软件能量启动初值（百分之一单位）
          <input
            id="dlt645-energy"
            type="number"
            min="0"
            max="99999999"
            step="1"
            value={
              Number.isFinite(config.energy_hundredths)
                ? config.energy_hundredths
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                energy_hundredths: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            0～99999999 的整数软件计数，不是物理测量值。
          </span>
        </label>
        <label htmlFor="dlt645-period">
          周期启动初值（分钟）
          <input
            id="dlt645-period"
            type="number"
            min="1"
            max="99"
            step="1"
            value={
              Number.isFinite(config.period_minutes)
                ? config.period_minutes
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                period_minutes: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
        </label>
      </div>
      <label htmlFor="dlt645-connections">
        最大并发连接数
        <input
          id="dlt645-connections"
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
        <span className="field-help">
          1～128；按当前并发 TCP 连接计数，不按累计连接次数计数。
        </span>
      </label>
      <label className="dlt645-boolean" htmlFor="dlt645-programming-key">
        <input
          id="dlt645-programming-key"
          type="checkbox"
          checked={config.programming_key_enabled}
          onChange={(event) =>
            onChange({
              ...config,
              programming_key_enabled: event.target.checked,
            })
          }
          disabled={disabled}
        />
        启用模拟编程键（允许可选写周期等受限软件写操作）
      </label>
      <p className="field-help">
        这是有限软件写操作的条件，不是全局只读开关。启用并应用后可单独运行“写周期并恢复”；默认 ALL 仅执行四类核心只读测试。
      </p>
      <details
        className="dlt645-security-details"
        open={securityOpen}
        onToggle={(event) => setSecurityOpen(event.currentTarget.open)}
      >
        <summary>扩展 03 安全模式配置（默认严格拒绝）</summary>
        <div className="dlt645-security-body">
          <label htmlFor="dlt645-security-mode">
            安全模式
            <select
              id="dlt645-security-mode"
              value={security.mode}
              onChange={(event) =>
                onChange({
                  ...config,
                  security:
                    event.target.value === "fixture"
                      ? { ...dlt645FixtureDefaults }
                      : { mode: "reject" },
                })
              }
              disabled={disabled}
            >
              <option value="reject">reject（严格拒绝）</option>
              <option value="fixture">fixture（固定传输样例）</option>
            </select>
          </label>
          <p className="field-help">
            仅验证固定字节请求与回应，不提供加密、MAC 或 ESAM（crypto_verified=false），请勿填写任何真实凭据。此可选测试不包含在 ALL。
          </p>
          {security.mode === "fixture" && (
            <div className="dlt645-fixture-grid">
              <label htmlFor="dlt645-request_di">
                请求 DI（4 字节）
                <select
                  id="dlt645-request_di"
                  value={security.request_di}
                  onChange={(event) =>
                    updateFixture("request_di", event.target.value)
                  }
                  disabled={disabled}
                >
                  <option value="07000001">07000001</option>
                  <option value="07000002">07000002</option>
                  <option value="07000003">07000003</option>
                </select>
              </label>
              <div className="dlt645-static-field">
                <span className="dlt645-static-label">回应 DI（4 字节）</span>
                <p className="dlt645-static-code">
                  <code>{security.response_di}</code>
                </p>
                <span className="field-help">
                  本实验 profile 固定为 070000FF。
                </span>
              </div>
              {(
                [
                  ["operator", "实验 operator（4 字节）", 8],
                  ["request_hex", "固定请求载荷（8 字节）", 16],
                  ["response_hex", "固定回应载荷（12 字节）", 24],
                ] as const
              ).map(([key, label, length]) => (
                <label
                  key={key}
                  className="dlt645-fixture-full"
                  htmlFor={`dlt645-${key}`}
                >
                  {label}
                  <input
                    id={`dlt645-${key}`}
                    value={security[key]}
                    onChange={(event) => updateFixture(key, event.target.value)}
                    disabled={disabled}
                    autoComplete="off"
                    spellCheck={false}
                  />
                  <span className="field-help">
                    恰好 {length} 位十六进制字符，不带 0x 或分隔符。
                  </span>
                </label>
              ))}
            </div>
          )}
        </div>
      </details>
      <div className="dlt645-summary-note">
        <p>{guideText("dlt645.runtime.state")}</p>
      </div>
    </>
  );
}
