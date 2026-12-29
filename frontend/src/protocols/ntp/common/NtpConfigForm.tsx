import { guideText } from "../../../framework/protocol-description.ts";
import type { NtpServerConfig, NtpServerSpec } from "./ntp-config.ts";

export default function NtpConfigForm({
  spec,
  config,
  onChange,
  disabled,
}: {
  spec: NtpServerSpec;
  config: NtpServerConfig;
  onChange: (config: NtpServerConfig) => void;
  disabled: boolean;
}) {
  return (
    <>
      <div className="ntp-binding-note">
        <strong>协议规范与无调钟模式</strong>
        <p>{guideText(spec.overviewGuideId)}</p>
      </div>
      <div className="field-row">
        <label htmlFor={`ntp-bind-${spec.path}`}>
          绑定 IPv4 地址
          <input
            id={`ntp-bind-${spec.path}`}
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
        <label htmlFor={`ntp-port-${spec.path}`}>
          UDP 监听端口
          <input
            id={`ntp-port-${spec.path}`}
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
            范围 1～65535（标准默认 {spec.defaultPort}；端口 &lt; 1024 自动附加最小
            NET_BIND_SERVICE 权限）。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor={`ntp-stratum-${spec.path}`}>
          本地层数（Stratum）
          <input
            id={`ntp-stratum-${spec.path}`}
            type="number"
            min="1"
            max="15"
            step="1"
            value={Number.isFinite(config.stratum) ? config.stratum : ""}
            onChange={(event) =>
              onChange({
                ...config,
                stratum: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            1～15（默认 2，映射到 chrony local stratum 指令）。
          </span>
        </label>
        <label htmlFor={`ntp-allow-${spec.path}`}>
          允许客户端网段（allow_cidr）
          <input
            id={`ntp-allow-${spec.path}`}
            value={config.allow_cidr}
            onChange={(event) =>
              onChange({ ...config, allow_cidr: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            IPv4 CIDR，如 0.0.0.0/0 或 192.168.1.0/24（映射到 chrony allow）。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor={`ntp-refid-${spec.path}`}>
          目标参考标识（reference_id）
          <input
            id={`ntp-refid-${spec.path}`}
            value={config.reference_id}
            maxLength={4}
            onChange={(event) =>
              onChange({ ...config, reference_id: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            1～4 位大写 ASCII 字母或数字（默认 LOCL）；chronyd 本地层模式报文 RefID 为 127.127.1.1。
          </span>
        </label>
      </div>
      <label
        className="ntp-boolean"
        htmlFor={`ntp-ratelimit-${spec.path}`}
      >
        <input
          id={`ntp-ratelimit-${spec.path}`}
          type="checkbox"
          checked={config.ratelimit_enabled}
          onChange={(event) =>
            onChange({ ...config, ratelimit_enabled: event.target.checked })
          }
          disabled={disabled}
        />
        启用响应限速（ratelimit interval 1 burst 8；默认关闭以免干扰高频客户端批测或模糊测试）
      </label>
      <div className="ntp-summary-note">
        <p>{guideText("ntp.server.runtime")}</p>
      </div>
    </>
  );
}
