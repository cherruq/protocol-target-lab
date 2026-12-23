import { guideText } from "../../../framework/protocol-description.ts";
import type { RtcpConfig } from "./rtcp-config.ts";

export default function RtcpConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: RtcpConfig;
  onChange: (config: RtcpConfig) => void;
  disabled: boolean;
}) {
  return (
    <>
      <div className="rtcp-binding-note">
        <strong>
          固定接收 profile：<code>{config.packet_profile}</code>
        </strong>
        <p>{guideText("rtcp.overview.summary")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="rtcp-bind">
          绑定 IPv4 地址
          <input
            id="rtcp-bind"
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
            单播 IPv4 或 0.0.0.0（禁止组播与广播地址）；以宿主机网络直接绑定。
          </span>
        </label>
        <label htmlFor="rtcp-port">
          UDP 端口
          <input
            id="rtcp-port"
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
            1～65535（默认 5005）；独立运行，不开启 RTP 5004 端口。
          </span>
        </label>
      </div>
      <label htmlFor="rtcp-packet-size">
        最大数据报容量（字节）
        <input
          id="rtcp-packet-size"
          type="number"
          min="64"
          max="65507"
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
          64～65507 字节，按完整 UDP 数据报计算。RTCP 报文须四字节对齐，因此 65507 容量下最大合法报文为 65504 字节；65507 仍是合法容量输入。
        </span>
      </label>
      <div className="rtcp-summary-note">
        <p>{guideText("rtcp.runtime.bounds")}</p>
      </div>
    </>
  );
}
