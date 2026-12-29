import { useEffect, useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  formatSeedRegisters,
  modbusResponseModeLabels,
  parseSeedRegisters,
  type ModbusResponseMode,
  type ModbusServerConfig,
  type ModbusServerSpec,
} from "./modbus-config.ts";

export default function ModbusConfigForm({
  spec,
  config,
  onChange,
  disabled,
}: {
  spec: ModbusServerSpec;
  config: ModbusServerConfig;
  onChange: (config: ModbusServerConfig) => void;
  disabled: boolean;
}) {
  const [seedText, setSeedText] = useState(() =>
    formatSeedRegisters(config.holding_register_seed),
  );
  const seedSignature = config.holding_register_seed.join(",");

  useEffect(() => {
    const parsed = parseSeedRegisters(seedText);
    const same =
      parsed.length === config.holding_register_seed.length &&
      parsed.every((v, idx) => Object.is(v, config.holding_register_seed[idx]));
    if (!same) {
      setSeedText(formatSeedRegisters(config.holding_register_seed));
    }
  }, [seedSignature]);

  return (
    <>
      <div className="modbus-binding-note">
        <strong>协议成帧与默认端口</strong>
        <p>{guideText(spec.overviewGuideId)}</p>
      </div>
      <div className="field-row">
        <label htmlFor={`modbus-bind-${spec.path}`}>
          绑定 IPv4 地址
          <input
            id={`modbus-bind-${spec.path}`}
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
        <label htmlFor={`modbus-port-${spec.path}`}>
          监听端口
          <input
            id={`modbus-port-${spec.path}`}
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
            范围 1～65535（默认 {spec.defaultPort}；端口 &lt; 1024 自动附加最小
            NET_BIND_SERVICE 权限）。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor={`modbus-unit-${spec.path}`}>
          站号（Unit ID）
          <input
            id={`modbus-unit-${spec.path}`}
            type="number"
            min="1"
            max="247"
            step="1"
            value={Number.isFinite(config.unit_id) ? config.unit_id : ""}
            onChange={(event) =>
              onChange({
                ...config,
                unit_id: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">1～247（默认 1）。</span>
        </label>
        <label htmlFor={`modbus-max-conn-${spec.path}`}>
          最大并发连接数
          <input
            id={`modbus-max-conn-${spec.path}`}
            type="number"
            min="1"
            max="100"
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
          <span className="field-help">1～100（默认 32，由 pymodbus 原生限制）。</span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor={`modbus-seed-${spec.path}`}>
          保持寄存器初始种子（0..N-1）
          <input
            id={`modbus-seed-${spec.path}`}
            value={seedText}
            onChange={(event) => {
              const next = event.target.value;
              setSeedText(next);
              onChange({
                ...config,
                holding_register_seed: parseSeedRegisters(next),
              });
            }}
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            逗号分隔的 1～16 个无符号 16 位整数（0–65535），例如 100, 200, 300, 400。
          </span>
        </label>
        <label htmlFor={`modbus-mode-${spec.path}`}>
          目标响应模式
          <select
            id={`modbus-mode-${spec.path}`}
            value={config.response_mode}
            onChange={(event) =>
              onChange({
                ...config,
                response_mode: event.target.value as ModbusResponseMode,
              })
            }
            disabled={disabled}
          >
            {(["normal", "illegal_function", "slave_busy"] as const).map(
              (mode) => (
                <option key={mode} value={mode}>
                  {modbusResponseModeLabels[mode]}
                </option>
              ),
            )}
          </select>
        </label>
      </div>
      <label className="modbus-boolean" htmlFor={`modbus-allow-write-${spec.path}`}>
        <input
          id={`modbus-allow-write-${spec.path}`}
          type="checkbox"
          checked={config.allow_write}
          onChange={(event) =>
            onChange({ ...config, allow_write: event.target.checked })
          }
          disabled={disabled}
        />
        允许写入（开启后 FC05/FC06/FC15/FC16 可修改内存寄存器与线圈，重启后恢复初始值）
      </label>
      <div className="modbus-summary-note">
        <p>{guideText("modbus.server.runtime")}</p>
      </div>
    </>
  );
}
