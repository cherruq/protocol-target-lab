import { guideText } from "../../../framework/protocol-description.ts";
import type { MqttConfig } from "./mqtt-config.ts";

export default function MqttConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: MqttConfig;
  onChange: (config: MqttConfig) => void;
  disabled: boolean;
}) {
  return (
    <>
      <div className="mqtt-note-box">
        <strong>协议实现与能力边界</strong>
        <p>{guideText("mqtt.overview.summary")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="mqtt-bind">
          绑定地址
          <input
            id="mqtt-bind"
            value={config.bind_ip}
            onChange={(event) =>
              onChange({ ...config, bind_ip: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">0.0.0.0 表示全部 IPv4 接口</span>
        </label>
        <label htmlFor="mqtt-port">
          TCP 端口
          <input
            id="mqtt-port"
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
          <span className="field-help">1～65535，默认 18883，不隐式监听 1883</span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="mqtt-connections">
          最大连接数
          <input
            id="mqtt-connections"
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
            1～128 个客户端连接（内置独立双会话验证至少需要 2）
          </span>
        </label>
        <label htmlFor="mqtt-packet-size">
          最大报文（字节）
          <input
            id="mqtt-packet-size"
            type="number"
            min="128"
            max="1048576"
            step="1"
            value={
              Number.isFinite(config.max_packet_size)
                ? config.max_packet_size
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                max_packet_size: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            128～1048576 字节，按完整 MQTT 报文（含固定报头与载荷）计数
          </span>
        </label>
      </div>
      <div className="mqtt-note-box">
        <p>{guideText("mqtt.runtime.isolation")}</p>
      </div>
    </>
  );
}
