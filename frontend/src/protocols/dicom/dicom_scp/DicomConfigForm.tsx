import { guideText } from "../../../framework/protocol-description.ts";
import {
  dicomResponseModeLabels,
  type DicomConfig,
  type DicomResponseMode,
} from "./dicom-config.ts";

export default function DicomConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: DicomConfig;
  onChange: (config: DicomConfig) => void;
  disabled: boolean;
}) {
  return (
    <>
      <div className="dicom-binding-note">
        <strong>协议实现与端点</strong>
        <p>{guideText("dicom.configuration.endpoint")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="dicom-bind">
          绑定 IPv4 地址
          <input
            id="dicom-bind"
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
        <label htmlFor="dicom-port">
          DICOM 端口
          <input
            id="dicom-port"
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
            范围 1～65535（标准 DICOM 端口默认 104；端口 &lt; 1024 自动附加最小
            NET_BIND_SERVICE 权限）。
          </span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="dicom-ae-title">
          本地 AE Title
          <input
            id="dicom-ae-title"
            value={config.ae_title}
            maxLength={16}
            onChange={(event) =>
              onChange({ ...config, ae_title: event.target.value })
            }
            disabled={disabled}
            required
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            1～16 个可见 ASCII 字符，不含首尾空格或反斜杠（默认 PLAB_SCP）。
          </span>
        </label>
        <label htmlFor="dicom-response-mode">
          目标响应模式
          <select
            id="dicom-response-mode"
            value={config.response_mode}
            onChange={(event) =>
              onChange({
                ...config,
                response_mode: event.target.value as DicomResponseMode,
              })
            }
            disabled={disabled}
          >
            {(
              ["normal", "store_out_of_resources", "echo_error"] as const
            ).map((mode) => (
              <option key={mode} value={mode}>
                {dicomResponseModeLabels[mode]}
              </option>
            ))}
          </select>
        </label>
      </div>
      <label className="dicom-boolean" htmlFor="dicom-require-called-ae">
        <input
          id="dicom-require-called-ae"
          type="checkbox"
          checked={config.require_called_ae}
          onChange={(event) =>
            onChange({ ...config, require_called_ae: event.target.checked })
          }
          disabled={disabled}
        />
        严格校验 Called AE Title（不匹配时返回 DICOM A-ASSOCIATE-RJ 拒绝关联）
      </label>
      <label className="dicom-boolean" htmlFor="dicom-tls">
        <input
          id="dicom-tls"
          type="checkbox"
          checked={config.tls_enabled}
          onChange={(event) =>
            onChange({ ...config, tls_enabled: event.target.checked })
          }
          disabled={disabled}
        />
        启用 DICOM over TLS 1.2+（共享实验证书 protocol-target-lab.test）
      </label>
      {config.tls_enabled && (
        <p className="field-help">
          客户端校验 DICOM TLS 服务端证书可使用共享实验 CA：{" "}
          <a href="/api/tls/lab.crt" download="lab.crt">
            下载实验 CA 证书（lab.crt）
          </a>
        </p>
      )}
      <div className="field-row">
        <label htmlFor="dicom-max-associations">
          最大并发关联数
          <input
            id="dicom-max-associations"
            type="number"
            min="1"
            max="64"
            step="1"
            value={
              Number.isFinite(config.maximum_associations)
                ? config.maximum_associations
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                maximum_associations: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            1～64（默认 16）；超限关联将收到 A-ASSOCIATE-RJ 拒绝。
          </span>
        </label>
        <label htmlFor="dicom-max-pdu">
          最大 PDU 大小（字节）
          <input
            id="dicom-max-pdu"
            type="number"
            min="4096"
            max="131072"
            step="1"
            value={
              Number.isFinite(config.maximum_pdu_size)
                ? config.maximum_pdu_size
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                maximum_pdu_size: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">4096～131072 字节（默认 16384）。</span>
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="dicom-max-dataset-bytes">
          C-STORE 最大数据集上限（字节）
          <input
            id="dicom-max-dataset-bytes"
            type="number"
            min="4096"
            max="4194304"
            step="1"
            value={
              Number.isFinite(config.max_dataset_bytes)
                ? config.max_dataset_bytes
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                max_dataset_bytes: event.currentTarget.valueAsNumber,
              })
            }
            disabled={disabled}
            required
          />
          <span className="field-help">
            4096～4194304 字节（默认 262144）；超限数据集解码前即返回 0xA700。
          </span>
        </label>
      </div>
      <div className="dicom-summary-note">
        <p>{guideText("dicom.runtime.state")}</p>
      </div>
    </>
  );
}
