import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  profinetFScenarios,
  profinetNScenarios,
  profinetScenarioLabels,
  type ProfinetConfig,
  type ProfinetFScenario,
  type ProfinetIpSuite,
  type ProfinetNScenario,
} from "./profinet-config.ts";

export default function ProfinetConfigForm({
  config: c,
  onChange,
  disabled,
}: {
  config: ProfinetConfig;
  onChange: (c: ProfinetConfig) => void;
  disabled: boolean;
}) {
  const [truncatedDraft, setTruncatedDraft] = useState<string | null>(null);

  const dcp = (delta: Partial<ProfinetConfig["dcp"]>) =>
    onChange({ ...c, dcp: { ...c.dcp, ...delta } });

  const truncatedDisplay =
    truncatedDraft !== null
      ? truncatedDraft
      : Number.isFinite(c.ptcp_f.truncated_follow_up_size)
        ? String(c.ptcp_f.truncated_follow_up_size)
        : "";

  const text = (
    id: string,
    label: string,
    value: string,
    change: (v: string) => void,
    help: string,
    maxLength?: number,
  ) => (
    <label htmlFor={`profinet-${id}`} key={id}>
      {label}
      <input
        id={`profinet-${id}`}
        value={value}
        maxLength={maxLength}
        disabled={disabled}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => change(e.target.value)}
      />
      <span className="field-help">{help}</span>
    </label>
  );

  return (
    <>
      <div className="profinet-binding-note">
        <strong>一个工作台 · 三个真实二层节点同时运行</strong>
        <p>{guideText("profinet.overview.summary")}</p>
      </div>

      {text(
        "peer-mac",
        "默认内置测试对端实际 MAC（test_peer_mac）",
        c.test_peer_mac,
        (v) => onChange({ ...c, test_peer_mac: v }),
        "与三个源节点 MAC 互异；不是源访问控制，外部工具可使用自己的真实单播 MAC。",
      )}

      <fieldset className="profinet-fieldset" disabled={disabled}>
        <legend>原生 DCP 节点（p-net 0.2.0）</legend>
        {text(
          "dcp-mac",
          "DCP 数据接口 MAC（dcp.mac）",
          c.dcp.mac,
          (v) => dcp({ mac: v }),
          "由独占数据接口 pn0 实际使用，须为非零单播 MAC。",
        )}
        {text(
          "initial-name",
          "初始站名（dcp.initial_station_name）",
          c.dcp.initial_station_name,
          (v) => dcp({ initial_station_name: v }),
          "小写 ASCII DNS 标签（1～240 字节）；仅初始化全新原生存储时生效，不是实时站名编辑。",
          240,
        )}
        <div className="profinet-ip-grid">
          {(["ip", "netmask", "gateway"] as const).map((k) =>
            text(
              `initial-${k}`,
              {
                ip: "初始 IPv4",
                netmask: "初始子网掩码",
                gateway: "初始网关",
              }[k],
              c.dcp.initial_ip_suite[k],
              (v) =>
                dcp({
                  initial_ip_suite: {
                    ...c.dcp.initial_ip_suite,
                    [k]: v,
                  } as ProfinetIpSuite,
                }),
              k === "gateway"
                ? "0.0.0.0 表示不装默认路由，否则须为同子网合法单播主机。"
                : "全零 suite 表示未配置；否则须符合原生连续掩码单播主机规则。",
            ),
          )}
        </div>
        <div className="test-config-notice">
          <strong>已有原生存储优先，保存或重启不会清空持久卷</strong>
          <p>{guideText("profinet.configuration.schema")}</p>
        </div>
      </fieldset>

      {(["ptcp_n", "ptcp_f"] as const).map((node) => {
        const n = c[node];
        const isF = node === "ptcp_f";
        return (
          <fieldset
            key={node}
            className="profinet-fieldset"
            disabled={disabled}
          >
            <legend>
              {isF
                ? "PTCP-F · Delay 带 FollowUp（FF41 + FF42）"
                : "PTCP-N · Delay 无 FollowUp（FF43）"}
            </legend>
            {text(
              `${node}-mac`,
              `${isF ? "PTCP-F" : "PTCP-N"} 接口 MAC（${node}.mac）`,
              n.mac,
              (v) => onChange({ ...c, [node]: { ...n, mac: v } }),
              "两个 PTCP macvlan 节点与 DCP、test_peer_mac 全部互异并始终并发。",
            )}
            <label htmlFor={`profinet-${node}-scenario`}>
              {`Delay 响应场景（${node}.scenario.mode）`}
              <select
                id={`profinet-${node}-scenario`}
                value={n.scenario.mode}
                disabled={disabled}
                onChange={(e) =>
                  onChange(
                    isF
                      ? {
                          ...c,
                          ptcp_f: {
                            ...c.ptcp_f,
                            scenario: {
                              mode: e.target.value as ProfinetFScenario,
                            },
                          },
                        }
                      : {
                          ...c,
                          ptcp_n: {
                            ...c.ptcp_n,
                            scenario: {
                              mode: e.target.value as ProfinetNScenario,
                            },
                          },
                        },
                  )
                }
              >
                {(isF ? profinetFScenarios : profinetNScenarios).map((mode) => (
                  <option key={mode} value={mode}>
                    {profinetScenarioLabels[mode]}
                  </option>
                ))}
              </select>
            </label>
            {isF && (
              <label htmlFor="profinet-truncated-size">
                FollowUp 截断长度（16～45 字节，非截断场景仍保存）
                <input
                  id="profinet-truncated-size"
                  type="text"
                  inputMode="numeric"
                  disabled={
                    disabled || c.ptcp_f.scenario.mode !== "truncated-follow-up"
                  }
                  value={truncatedDisplay}
                  onChange={(e) => {
                    const raw = e.target.value;
                    setTruncatedDraft(raw);
                    const trimmed = raw.trim();
                    onChange({
                      ...c,
                      ptcp_f: {
                        ...c.ptcp_f,
                        truncated_follow_up_size: /^\d+$/.test(trimmed)
                          ? Number(trimmed)
                          : Number.NaN,
                      },
                    });
                  }}
                  onBlur={() => setTruncatedDraft(null)}
                />
                <span className="field-help">
                  仅 truncated-follow-up 场景发送截断帧，其他场景保留原值并参与配置指纹。
                </span>
              </label>
            )}
            <p className="field-help">
              两节点均核验 Sync / FollowUp 配对与 Announce，仅改变本节点 Delay 故障输出，不同步宿主机时钟。
            </p>
          </fieldset>
        );
      })}
    </>
  );
}
