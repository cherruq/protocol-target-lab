import { guideText } from "../../../framework/protocol-description.ts";
import {
  ftpDefaults,
  validMaxFileBytes,
  type FtpConfig,
} from "./ftp-config.ts";

export default function FtpConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: FtpConfig;
  onChange: (config: FtpConfig) => void;
  disabled: boolean;
}) {
  const toggleAllowWrite = (checked: boolean) => {
    onChange({
      ...config,
      allow_write: checked,
      max_file_bytes:
        !checked && !validMaxFileBytes(config.max_file_bytes)
          ? ftpDefaults.max_file_bytes
          : config.max_file_bytes,
    });
  };

  return (
    <>
      <div className="ftp-binding-note">
        <strong>协议实现与端点</strong>
        <p>{guideText("ftp.configuration.endpoint")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="ftp-bind">
          绑定 IPv4 地址
          <input
            id="ftp-bind"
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
        <label htmlFor="ftp-port">
          FTP 控制端口
          <input
            id="ftp-port"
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
            范围 1～65535（RFC 959 默认 21；端口 &lt; 1024 自动附加最小 NET_BIND_SERVICE 权限）。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="ftp-pasv-start">
          被动端口起始（PASV）
          <input
            id="ftp-pasv-start"
            type="number"
            min="1024"
            max="65535"
            step="1"
            value={
              Number.isFinite(config.passive_port_start)
                ? config.passive_port_start
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                passive_port_start: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            1024～65535，与控制端口不得重叠。
          </span>
        </label>
        <label htmlFor="ftp-pasv-end">
          被动端口结束（PASV）
          <input
            id="ftp-pasv-end"
            type="number"
            min="1024"
            max="65535"
            step="1"
            value={
              Number.isFinite(config.passive_port_end)
                ? config.passive_port_end
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                passive_port_end: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            不小于起始端口，区间跨度 1～64 个端口。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="ftp-masquerade">
          NAT 伪装地址（masquerade_address，可选）
          <input
            id="ftp-masquerade"
            value={config.masquerade_address}
            placeholder="留空表示自动"
            onChange={(event) =>
              onChange({ ...config, masquerade_address: event.target.value })
            }
            disabled={disabled}
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            留空自动使用监听套接字地址；跨 NAT 时填写单播 IPv4 用于 PASV 227 通告。
          </span>
        </label>
        <label htmlFor="ftp-banner">
          220 欢迎横幅
          <input
            id="ftp-banner"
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
            1～128 个可见 ASCII 字符（不含 CR/LF 控制字符）。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="ftp-username">
          认证用户名
          <input
            id="ftp-username"
            value={config.username}
            onChange={(event) =>
              onChange({ ...config, username: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            1～64 个可见 ASCII 字符（不可为保留名 anonymous）。
          </span>
        </label>
        <label htmlFor="ftp-password">
          认证口令（日志严格脱敏）
          <input
            id="ftp-password"
            type="password"
            value={config.password}
            onChange={(event) =>
              onChange({ ...config, password: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            1～64 个可见 ASCII 字符；永不以明文输出到日志或报告。
          </span>
        </label>
      </div>
      <label className="ftp-boolean" htmlFor="ftp-anonymous">
        <input
          id="ftp-anonymous"
          type="checkbox"
          checked={config.anonymous_enabled}
          onChange={(event) =>
            onChange({ ...config, anonymous_enabled: event.target.checked })
          }
          disabled={disabled}
        />
        允许只读匿名登录（anonymous）
      </label>
      <label className="ftp-boolean" htmlFor="ftp-allow-write">
        <input
          id="ftp-allow-write"
          type="checkbox"
          checked={config.allow_write}
          onChange={(event) => toggleAllowWrite(event.target.checked)}
          disabled={disabled}
        />
        允许认证用户在容器隔离临时目录内写入/删除（停止后自动清理）
      </label>
      <div className="field-row">
        <label htmlFor="ftp-max-file-bytes">
          单文件上传上限（字节）
          <input
            id="ftp-max-file-bytes"
            type="number"
            min="1024"
            max="1048576"
            step="1"
            value={
              Number.isFinite(config.max_file_bytes)
                ? config.max_file_bytes
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                max_file_bytes: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled || !config.allow_write}
            required={config.allow_write}
          />
          <span className="field-help">
            1024～1048576 字节（默认 65536）；启用写入时限制 STOR/APPE 大小，超限返回 552。
          </span>
        </label>
        <label htmlFor="ftp-max-connections">
          最大并发连接数
          <input
            id="ftp-max-connections"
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
          <span className="field-help">1～128；超限连接将收到 421 拒绝。</span>
        </label>
      </div>
      <div className="ftp-summary-note">
        <p>{guideText("ftp.runtime.state")}</p>
      </div>
    </>
  );
}
