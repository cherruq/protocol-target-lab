import { guideText } from "../../../framework/protocol-description.ts";
import {
  vxlanModeLabels,
  vxlanModes,
  type VxlanConfig,
  type VxlanMode,
} from "./vxlan-config.ts";

function parseIntegerInput(raw: string): number {
  const trimmed = raw.trim();
  if (!trimmed) return Number.NaN;
  return Number(trimmed);
}

export default function VxlanConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: VxlanConfig;
  onChange: (config: VxlanConfig) => void;
  disabled: boolean;
}) {
  const textField = (
    key:
      | "bind_ip"
      | "peer_ip"
      | "inner_ip"
      | "inner_mac"
      | "requester_ip"
      | "requester_mac",
    label: string,
  ) => (
    <label htmlFor={`vxlan-${key}`} key={key}>
      {label}
      <input
        id={`vxlan-${key}`}
        value={config[key]}
        disabled={disabled}
        required
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => onChange({ ...config, [key]: e.target.value })}
      />
    </label>
  );

  const numberField = (
    key: "port" | "peer_port" | "source_port" | "vni",
    label: string,
    min: number,
    max: number,
  ) => (
    <label htmlFor={`vxlan-${key}`} key={key}>
      {label}
      <input
        id={`vxlan-${key}`}
        type="number"
        min={min}
        max={max}
        step={1}
        value={Number.isFinite(config[key]) ? config[key] : ""}
        disabled={disabled}
        required
        onChange={(e) =>
          onChange({ ...config, [key]: parseIntegerInput(e.currentTarget.value) })
        }
      />
    </label>
  );

  return (
    <>
      <div className="vxlan-binding-note">
        <strong>
          有限 IPv4 单播 VTEP · 固定 profile：<code>{config.wire_profile}</code>
        </strong>
        <p>{guideText("vxlan.overview.summary")}</p>
      </div>

      <fieldset className="vxlan-config-group">
        <legend>外层 UDP 端点与固定回程</legend>
        <div className="field-row">
          {textField("bind_ip", "目标绑定 IPv4")}
          {numberField("port", "目标接收端口（1～65535）", 1, 65535)}
        </div>
        <div className="field-row">
          {textField("peer_ip", "固定对端 IPv4")}
          {numberField("peer_port", "固定对端接收端口（1～65535）", 1, 65535)}
        </div>
        <div className="field-row">
          {numberField("source_port", "目标发送源端口（49152～65535）", 49152, 65535)}
          {numberField("vni", "VNI（0～16777215）", 0, 16777215)}
        </div>
        <p className="field-help">
          Reply 始终从目标源端口发往固定对端接收端口，不反射 Request 源端口；外层 IP 相同时三个端口必须互不相同。
        </p>
      </fieldset>

      <fieldset className="vxlan-config-group">
        <legend>内层 Ethernet / IPv4 ARP 角色</legend>
        <div className="field-row">
          {textField("inner_ip", "目标内层 IPv4")}
          {textField("inner_mac", "目标内层 MAC")}
        </div>
        <div className="field-row">
          {textField("requester_ip", "请求者内层 IPv4（允许 0.0.0.0）")}
          {textField("requester_mac", "请求者内层 MAC")}
        </div>
        <p className="field-help">
          内层目标与请求者 IP、MAC 须互不相同；MAC 须为六组完整十六进制字节的非零单播地址，保存时自动规范为小写。
        </p>
      </fieldset>

      <fieldset className="vxlan-config-group">
        <legend>帧补齐与目标模式</legend>
        <div className="field-row">
          <label htmlFor="vxlan-padding">
            Reply 尾部补齐字节
            <select
              id="vxlan-padding"
              value={config.reply_padding}
              disabled={disabled}
              onChange={(e) =>
                onChange({
                  ...config,
                  reply_padding: Number(e.target.value) as 0 | 18,
                })
              }
            >
              <option value={0}>0 字节（内层 42B / UDP 50B）</option>
              <option value={18}>18 字节（内层 60B / UDP 68B，不含 FCS）</option>
            </select>
          </label>
          <label htmlFor="vxlan-mode">
            目标端场景模式（11 种）
            <select
              id="vxlan-mode"
              value={config.scenario.mode}
              disabled={disabled}
              onChange={(e) =>
                onChange({
                  ...config,
                  scenario: { mode: e.target.value as VxlanMode },
                })
              }
            >
              {vxlanModes.map((mode) => (
                <option key={mode} value={mode}>
                  {vxlanModeLabels[mode]}
                </option>
              ))}
            </select>
          </label>
        </div>
      </fieldset>

      <div className="vxlan-summary-note">
        <p>{guideText("vxlan.configuration.inner_and_scenario")}</p>
      </div>
    </>
  );
}
