import { guideText } from "../../../framework/protocol-description.ts";
import { updateIec101Channel, type Iec101Config } from "./iec101-config.ts";

export default function Iec101ConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: Iec101Config;
  onChange: (config: Iec101Config) => void;
  disabled: boolean;
}) {
  return (
    <>
      <div className="iec101-note-box">
        <strong>固定双通道 · 非平衡传输</strong>
        <p>
          Profile 固定为 <code>iec101-unbalanced-dual</code>，两个通道同时启用，
          link / COT / CA / IOA 宽度分别固定为 <code>1/1/1/1</code> 与{" "}
          <code>2/2/2/3</code>。
        </p>
        <p>
          原生 PTY termios 参数固定为 <code>9600 / 8 / N / 1</code>
          ；仅表示软件串口配置，不代表物理 RS-232/485 线速或电平验收。
        </p>
      </div>
      <label htmlFor="iec101-bind">
        绑定地址
        <input
          id="iec101-bind"
          value={config.bind_ip}
          onChange={(e) => onChange({ ...config, bind_ip: e.target.value })}
          disabled={disabled}
          required
          autoComplete="off"
          spellCheck={false}
        />
        <span className="field-help">
          单播 IPv4 或 0.0.0.0（全部 IPv4 接口）；两个通道共享同一绑定地址。
        </span>
      </label>
      <div className="iec101-channels">
        {(["single", "double"] as const).map((kind) => {
          const channel = config[kind];
          const max = kind === "single" ? 254 : 65534;
          const maxIoa = kind === "single" ? 255 : 16777215;
          return (
            <fieldset key={kind} className="iec101-channel" disabled={disabled}>
              <legend>
                {kind === "single"
                  ? "单字节通道 single · 1/1/1/1"
                  : "双字节通道 double · 2/2/2/3"}
              </legend>
              <div className="iec101-channel-grid">
                {(
                  [
                    ["port", "TCP 端口", 1, 65535],
                    ["link_address", "链路地址", 1, max],
                    ["common_address", "公共地址（CA）", 1, max],
                  ] as const
                ).map(([key, label, min, limit]) => (
                  <label key={key} htmlFor={`iec101-${kind}-${key}`}>
                    {label}
                    <input
                      id={`iec101-${kind}-${key}`}
                      type="number"
                      min={min}
                      max={limit}
                      step="1"
                      value={Number.isFinite(channel[key]) ? channel[key] : ""}
                      onChange={(e) =>
                        onChange(
                          updateIec101Channel(config, kind, {
                            [key]: e.currentTarget.valueAsNumber,
                          }),
                        )
                      }
                      required
                    />
                  </label>
                ))}
                {kind === "single" ? (
                  <div className="iec101-fixed-field">
                    <span className="iec101-fixed-label">发起地址（OA）</span>
                    <p>
                      <code>0 · 不在线编码</code>
                    </p>
                    <span className="field-help">
                      一字节 COT 不含 OA，协议报告中以 null 表示。
                    </span>
                  </div>
                ) : (
                  <label htmlFor="iec101-double-originator_address">
                    发起地址（OA）
                    <input
                      id="iec101-double-originator_address"
                      type="number"
                      min="0"
                      max="255"
                      step="1"
                      value={
                        Number.isFinite(channel.originator_address)
                          ? channel.originator_address
                          : ""
                      }
                      onChange={(e) =>
                        onChange(
                          updateIec101Channel(config, kind, {
                            originator_address: e.currentTarget.valueAsNumber,
                          }),
                        )
                      }
                      required
                    />
                  </label>
                )}
                <label htmlFor={`iec101-${kind}-ioa`}>
                  单点 IOA
                  <input
                    id={`iec101-${kind}-ioa`}
                    type="number"
                    min="1"
                    max={maxIoa}
                    step="1"
                    value={
                      Number.isFinite(channel.point.ioa)
                        ? channel.point.ioa
                        : ""
                    }
                    onChange={(e) =>
                      onChange(
                        updateIec101Channel(config, kind, {
                          point: { ioa: e.currentTarget.valueAsNumber },
                        }),
                      )
                    }
                    required
                  />
                </label>
              </div>
              <div className="iec101-channel-flags">
                <label
                  className="iec101-checkbox"
                  htmlFor={`iec101-${kind}-value`}
                >
                  <input
                    id={`iec101-${kind}-value`}
                    type="checkbox"
                    checked={channel.point.value}
                    onChange={(e) =>
                      onChange(
                        updateIec101Channel(config, kind, {
                          point: { value: e.target.checked },
                        }),
                      )
                    }
                  />
                  模拟单点值：{channel.point.value ? "true（1）" : "false（0）"}
                </label>
                <label
                  className="iec101-checkbox"
                  htmlFor={`iec101-${kind}-e5`}
                >
                  <input
                    id={`iec101-${kind}-e5`}
                    type="checkbox"
                    checked={channel.single_char_ack}
                    onChange={(e) =>
                      onChange(
                        updateIec101Channel(config, kind, {
                          single_char_ack: e.target.checked,
                        }),
                      )
                    }
                  />
                  启用单字符 E5 应答
                </label>
              </div>
              <p className="field-help">
                E5 仅是合法链路 ACK / 空数据应答，不代表总召唤完成；GI
                仍需返回 ACT_CON、COT20 单点数据与 ACT_TERM。
              </p>
            </fieldset>
          );
        })}
      </div>
      <div className="iec101-note-box">
        <strong>双通道与软件串口说明</strong>
        <p>{guideText("iec101.configuration.channels")}</p>
      </div>
    </>
  );
}
