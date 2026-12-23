import { guideText } from "../../../framework/protocol-description.ts";
import type { RtpConfig } from "./rtp-config.ts";

export default function RtpConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: RtpConfig;
  onChange: (config: RtpConfig) => void;
  disabled: boolean;
}) {
  return (
    <>
      <div className="rtp-binding-note">
        <strong>RFC3550 RTPv2 单向结构接收</strong>
        <p>{guideText("rtp.overview.summary")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="rtp-bind">
          绑定 IPv4 地址
          <input
            id="rtp-bind"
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
        <label htmlFor="rtp-port">
          UDP 端口
          <input
            id="rtp-port"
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
            1～65535（默认 5004）；不开启 RTCP 5005 端口。
          </span>
        </label>
      </div>
      <label htmlFor="rtp-packet-size">
        最大 UDP 报文大小（字节）
        <input
          id="rtp-packet-size"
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
          64～65507 字节；限制完整 UDP 载荷上限（含头部、CSRC、扩展与填充），合法 12 字节空载荷报文仍会被接受。
        </span>
      </label>
      <div className="rtp-summary-note">
        <p>{guideText("rtp.runtime.bounds")}</p>
      </div>
    </>
  );
}
