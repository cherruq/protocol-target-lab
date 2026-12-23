import { useState } from "react";
import { invokeRole } from "../../../framework/role-api";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  changeMplsLink,
  mplsLinkModeLabels,
  mplsScenarios,
  mplsScenarioLabels,
  type EthernetInterfaceChoice,
  type MplsConfig,
  type MplsLink,
  type MplsScenario,
} from "./mpls-config.ts";

export default function MplsConfigForm({
  config,
  onChange,
  disabled,
  interfaceDraft,
  onInterfaceDraftChange,
}: {
  config: MplsConfig;
  onChange: (c: MplsConfig) => void;
  disabled: boolean;
  interfaceDraft: string;
  onInterfaceDraftChange: (v: string) => void;
}) {
  const [interfaces, setInterfaces] = useState<EthernetInterfaceChoice[]>([]);
  const [ifaceLoading, setIfaceLoading] = useState(false);
  const [ifaceError, setIfaceError] = useState("");
  const [numericDrafts, setNumericDrafts] = useState<Record<string, string>>(
    {},
  );

  async function refreshInterfaces() {
    setIfaceLoading(true);
    setIfaceError("");
    try {
      const list = await invokeRole<EthernetInterfaceChoice[]>(
        "mpls_icmp_echo_responder",
        "interfaces",
      );
      setInterfaces(Array.isArray(list) ? list : []);
    } catch (error) {
      setIfaceError((error as Error).message);
    } finally {
      setIfaceLoading(false);
    }
  }

  function numericValue(key: "label" | "reply_ttl"): string {
    if (Object.hasOwn(numericDrafts, key)) return numericDrafts[key];
    return Number.isFinite(config[key]) ? String(config[key]) : "";
  }

  function onNumericChange(key: "label" | "reply_ttl", raw: string) {
    setNumericDrafts((prev) => ({ ...prev, [key]: raw }));
    const trimmed = raw.trim();
    if (/^\d+$/.test(trimmed)) {
      onChange({ ...config, [key]: Number(trimmed) });
    } else {
      onChange({ ...config, [key]: Number.NaN });
    }
  }

  function onNumericBlur(key: "label" | "reply_ttl") {
    setNumericDrafts((prev) => {
      if (!Object.hasOwn(prev, key)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  }

  const textField = (
    key: "source_mac" | "client_mac" | "source_ip" | "client_ip",
    label: string,
    help: string,
  ) => (
    <label key={key} htmlFor={`mpls-${key}`}>
      {label}
      <input
        id={`mpls-${key}`}
        value={config[key]}
        disabled={disabled}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => onChange({ ...config, [key]: e.target.value })}
      />
      <span className="field-help">{help}</span>
    </label>
  );

  return (
    <>
      <div className="mpls-binding-note">
        <strong>单标签 MPLS / IPv4 / ICMP Echo 软件目标（无应用端口）</strong>
        <p>{guideText("mpls.overview.summary")}</p>
      </div>

      <label htmlFor="mpls-link">
        二层链路模式
        <select
          id="mpls-link"
          value={config.link.mode}
          disabled={disabled}
          onChange={(e) => {
            if (config.link.mode === "host-interface") {
              onInterfaceDraftChange(config.link.interface);
            }
            onChange(
              changeMplsLink(
                config,
                e.target.value as MplsLink["mode"],
                interfaceDraft,
              ),
            );
          }}
        >
          <option value="docker-bridge">
            {mplsLinkModeLabels["docker-bridge"]}
          </option>
          <option value="host-interface">
            {mplsLinkModeLabels["host-interface"]}
          </option>
        </select>
        <span className="field-help">
          各链路分支的输入在本页暂存；保存后原子替换所选 link 分支。
        </span>
      </label>

      {config.link.mode === "host-interface" ? (
        <>
          <div className="mpls-iface-toolbar">
            <button
              type="button"
              className="button"
              disabled={disabled || ifaceLoading}
              onClick={() => void refreshInterfaces()}
            >
              {ifaceLoading ? "正在读取宿主机接口…" : "列出宿主机以太网接口"}
            </button>
            {ifaceError && (
              <span className="inline-error" role="alert">
                {ifaceError}
              </span>
            )}
          </div>
          {interfaces.length > 0 && (
            <div className="mpls-iface-chips">
              {interfaces.map((item) => (
                <button
                  key={item.name}
                  type="button"
                  className="button mpls-iface-chip"
                  disabled={disabled}
                  onClick={() => {
                    onInterfaceDraftChange(item.name);
                    onChange({
                      ...config,
                      link: { mode: "host-interface", interface: item.name },
                      source_mac: item.mac,
                    });
                  }}
                >
                  {item.name} ({item.up ? "UP" : "DOWN"} · {item.mac})
                </button>
              ))}
            </div>
          )}
          <label htmlFor="mpls-interface">
            宿主机既有以太网接口名
            <input
              id="mpls-interface"
              value={config.link.interface}
              maxLength={15}
              disabled={disabled}
              autoComplete="off"
              spellCheck={false}
              onChange={(e) => {
                onInterfaceDraftChange(e.target.value);
                onChange({
                  ...config,
                  link: { mode: "host-interface", interface: e.target.value },
                });
              }}
            />
            <span className="field-help">
              只读核对实际 UP 以太网接口，其真实 MAC 须与 source_mac 一致；不修改宿主机网络或原生 MPLS 路由。
            </span>
          </label>
        </>
      ) : (
        <p className="field-help">
          默认新建本工作台专属内部 Docker Bridge，目标与一次性验证对端使用独立 veth 并各自赋予配置的角色 MAC。
        </p>
      )}

      <div className="field-row">
        {textField(
          "source_mac",
          "目标以太网 MAC（source_mac）",
          "6 字节非零单播 MAC；bridge 模式分配给目标 veth，host 模式须匹配真实 NIC。",
        )}
        {textField(
          "client_mac",
          "客户端以太网 MAC（client_mac）",
          "须与目标 MAC 不同；host 外部客户端须在其本机显式选择对应接口。",
        )}
      </div>

      <div className="field-row">
        {textField(
          "source_ip",
          "目标协议角色 IPv4（source_ip）",
          "MPLS 内层请求目的 / 普通回复源 IPv4；仅协议角色，不配置为 OS 地址。",
        )}
        {textField(
          "client_ip",
          "客户端协议角色 IPv4（client_ip）",
          "MPLS 内层请求源 / 回复目的 IPv4；须与目标及真实 OS/网桥地址互不冲突。",
        )}
      </div>

      <div className="field-row">
        <label htmlFor="mpls-label">
          单 shim MPLS label（16–1048575）
          <input
            id="mpls-label"
            type="text"
            inputMode="numeric"
            disabled={disabled}
            value={numericValue("label")}
            onChange={(e) => onNumericChange("label", e.currentTarget.value)}
            onBlur={() => onNumericBlur("label")}
          />
          <span className="field-help">
            20 bit 普通单标签，仅接受 S=1 且精确匹配此值的 MPLS 请求。
          </span>
        </label>
        <label htmlFor="mpls-reply_ttl">
          普通 IPv4 回复 TTL（1–255）
          <input
            id="mpls-reply_ttl"
            type="text"
            inputMode="numeric"
            disabled={disabled}
            value={numericValue("reply_ttl")}
            onChange={(e) =>
              onNumericChange("reply_ttl", e.currentTarget.value)
            }
            onBlur={() => onNumericBlur("reply_ttl")}
          />
          <span className="field-help">
            生成未打标签 0x0800 IPv4 Echo Reply 时使用的外层 IPv4 TTL。
          </span>
        </label>
      </div>

      <label htmlFor="mpls-scenario">
        目标输出场景（14 种有限模式）
        <select
          id="mpls-scenario"
          value={config.scenario.mode}
          disabled={disabled}
          onChange={(e) =>
            onChange({
              ...config,
              scenario: { mode: e.target.value as MplsScenario },
            })
          }
        >
          {mplsScenarios.map((mode) => (
            <option key={mode} value={mode}>
              {mplsScenarioLabels[mode]}
            </option>
          ))}
        </select>
      </label>

      <div
        className={
          config.scenario.mode === "short-ethernet"
            ? "test-config-notice"
            : "mpls-summary-note"
        }
      >
        <strong>
          {config.scenario.mode === "short-ethernet"
            ? "short-ethernet 13 字节短帧边界提示"
            : "当前场景说明"}
        </strong>
        <p>
          {config.scenario.mode === "short-ethernet"
            ? "13 字节以太网短帧在多数 Linux 内核上会触发 AF_PACKET send EINVAL (22) 拒绝而不会杀死服务；原实收用例将标记为 environment_limited（passed=false），如需验证真实内核拒绝边界请重启应用后单独执行 TX_BOUNDARY。"
            : "内置测试始终针对当前生效配置快照，不会自动切回 normal；故障场景通过仅证明目标按配置输出，不代表 normal 互通。"}
        </p>
      </div>
    </>
  );
}
