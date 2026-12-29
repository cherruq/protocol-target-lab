import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import type { LldpConfig } from "./lldp-config.ts";

export default function LldpConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: LldpConfig;
  onChange: (next: LldpConfig) => void;
  disabled: boolean;
}) {
  const [numericDrafts, setNumericDrafts] = useState<Record<string, string>>(
    {},
  );

  function numericValue(key: "tx_interval" | "tx_hold"): string {
    if (Object.hasOwn(numericDrafts, key)) return numericDrafts[key];
    return Number.isInteger(config[key]) ? String(config[key]) : "";
  }

  function onNumericChange(key: "tx_interval" | "tx_hold", raw: string) {
    setNumericDrafts((prev) => ({ ...prev, [key]: raw }));
    const trimmed = raw.trim();
    if (/^-?\d+$/.test(trimmed)) {
      onChange({ ...config, [key]: Number(trimmed) });
    } else {
      onChange({ ...config, [key]: Number.NaN });
    }
  }

  function onNumericBlur(key: "tx_interval" | "tx_hold") {
    setNumericDrafts((prev) => {
      if (!Object.hasOwn(prev, key)) return prev;
      const trimmed = prev[key].trim();
      if (!/^-?\d+$/.test(trimmed)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  }

  const previewTtl =
    Number.isInteger(config.tx_interval) &&
    config.tx_interval >= 1 &&
    Number.isInteger(config.tx_hold) &&
    config.tx_hold >= 2
      ? config.tx_interval * config.tx_hold
      : null;

  return (
    <div className="lldp-form-body">
      <p className="field-help">{guideText("lldp.configuration.schema")}</p>

      <fieldset className="lldp-fieldset" disabled={disabled}>
        <legend>LLDP 系统与端口通告 TLV</legend>
        <div className="field-row">
          <div className="field">
            <label htmlFor="lldp-system-name">系统名称（System Name · TLV 5）</label>
            <input
              id="lldp-system-name"
              type="text"
              value={config.system_name}
              onChange={(event) =>
                onChange({ ...config, system_name: event.target.value })
              }
            />
            <span className="field-help">1～64 字符，仅允许字母、数字及 . _ -</span>
          </div>

          <div className="field">
            <label htmlFor="lldp-port-description">端口描述（Port Description · TLV 4）</label>
            <input
              id="lldp-port-description"
              type="text"
              value={config.port_description}
              onChange={(event) =>
                onChange({ ...config, port_description: event.target.value })
              }
            />
            <span className="field-help">1～64 字节可打印 ASCII，禁止引号、? 与 Shell 元字符</span>
          </div>
        </div>

        <div className="field">
          <label htmlFor="lldp-system-description">系统描述（System Description · TLV 6）</label>
          <input
            id="lldp-system-description"
            type="text"
            value={config.system_description}
            onChange={(event) =>
              onChange({ ...config, system_description: event.target.value })
            }
          />
          <span className="field-help">1～128 字节可打印 ASCII，禁止引号、? 与 Shell 元字符</span>
        </div>
      </fieldset>

      <fieldset className="lldp-fieldset" disabled={disabled}>
        <legend>周期、TTL 与运行模式</legend>
        <div className="field-row">
          <div className="field">
            <label htmlFor="lldp-tx-interval">发送间隔（tx_interval，秒）</label>
            <input
              id="lldp-tx-interval"
              type="text"
              inputMode="numeric"
              value={numericValue("tx_interval")}
              onChange={(event) =>
                onNumericChange("tx_interval", event.target.value)
              }
              onBlur={() => onNumericBlur("tx_interval")}
            />
            <span className="field-help">整数范围 1～300 秒（默认 5 秒）</span>
          </div>

          <div className="field">
            <label htmlFor="lldp-tx-hold">保持倍数（tx_hold）</label>
            <input
              id="lldp-tx-hold"
              type="text"
              inputMode="numeric"
              value={numericValue("tx_hold")}
              onChange={(event) =>
                onNumericChange("tx_hold", event.target.value)
              }
              onBlur={() => onNumericBlur("tx_hold")}
            />
            <span className="field-help">
              整数范围 2～10 倍（当前通告 TTL：
              {previewTtl !== null ? `${previewTtl} 秒` : "待补全有效整数"}）
            </span>
          </div>
        </div>

        <label className="lldp-checkbox">
          <input
            id="lldp-receive-only"
            type="checkbox"
            checked={config.receive_only}
            onChange={(event) =>
              onChange({ ...config, receive_only: event.target.checked })
            }
          />
          <span>只接收模式（receive_only · 启用 lldpd rx-only，仅学习邻居不发送 LLDPDU）</span>
        </label>
      </fieldset>

      <fieldset className="lldp-fieldset" disabled={disabled}>
        <legend>隔离二层网桥（owned-data-l2）MAC 身份</legend>
        <div className="field-row">
          <div className="field">
            <label htmlFor="lldp-agent-mac">LLDP Agent 数据口 MAC（agent_mac）</label>
            <input
              id="lldp-agent-mac"
              type="text"
              value={config.agent_mac}
              onChange={(event) =>
                onChange({ ...config, agent_mac: event.target.value })
              }
            />
            <span className="field-help">非零单播 MAC，须与验证对端 MAC 互异</span>
          </div>

          <div className="field">
            <label htmlFor="lldp-peer-mac">内置验证对端 MAC（test_peer_mac）</label>
            <input
              id="lldp-peer-mac"
              type="text"
              value={config.test_peer_mac}
              onChange={(event) =>
                onChange({ ...config, test_peer_mac: event.target.value })
              }
            />
            <span className="field-help">一次性验证容器在 data 网桥上的单播 MAC</span>
          </div>
        </div>
      </fieldset>
    </div>
  );
}
