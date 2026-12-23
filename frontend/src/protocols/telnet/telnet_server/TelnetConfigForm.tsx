import { guideText } from "../../../framework/protocol-description.ts";
import { bannerByteLength, type TelnetConfig } from "./telnet-config.ts";

export default function TelnetConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: TelnetConfig;
  onChange: (config: TelnetConfig) => void;
  disabled: boolean;
}) {
  return (
    <>
      <div className="telnet-stack-note">
        <strong>真实协议栈与实验应用边界</strong>
        <p>{guideText("telnet.overview.summary")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="telnet-bind">
          绑定 IPv4 地址
          <input
            id="telnet-bind"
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
        <label htmlFor="telnet-port">
          TCP 端口
          <input
            id="telnet-port"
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
      <label htmlFor="telnet-banner">
        欢迎语（Banner）
        <input
          id="telnet-banner"
          value={config.banner}
          onChange={(event) =>
            onChange({ ...config, banner: event.target.value })
          }
          disabled={disabled}
          required
          autoComplete="off"
          spellCheck={false}
        />
        <span className="field-help">
          UTF-8 {bannerByteLength(config.banner)} / 256 字节；单行非空文本，不能包含
          ASCII 控制字符。
        </span>
      </label>
      <div className="field-row">
        <label htmlFor="telnet-connections">
          最大并发连接数
          <input
            id="telnet-connections"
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
            1～128；按当前并发已接受连接计数，不按累计连接次数计数。
          </span>
        </label>
        <label htmlFor="telnet-line-bytes">
          最大输入行（字节）
          <input
            id="telnet-line-bytes"
            type="number"
            min="64"
            max="65536"
            step="1"
            value={
              Number.isFinite(config.max_line_bytes)
                ? config.max_line_bytes
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                max_line_bytes: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            64～65536 字节，去掉行尾 CRLF 后计数。
          </span>
        </label>
      </div>
      <div className="telnet-summary-note">
        <p>{guideText("telnet.runtime.guards")}</p>
      </div>
    </>
  );
}
