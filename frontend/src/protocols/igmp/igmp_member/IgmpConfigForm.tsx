import { useState } from "react";
import { invokeRole } from "../../../framework/role-api";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  changeIgmpLink,
  igmpLinkModeLabels,
  type EthernetInterfaceChoice,
  type IgmpConfig,
  type IgmpLinkDrafts,
  type IgmpLinkMode,
  type IgmpVxlanLink,
} from "./igmp-config.ts";

export default function IgmpConfigForm({
  config,
  linkDrafts,
  onLinkDrafts,
  onChange,
  disabled,
}: {
  config: IgmpConfig;
  linkDrafts: IgmpLinkDrafts;
  onLinkDrafts: (d: IgmpLinkDrafts) => void;
  onChange: (c: IgmpConfig) => void;
  disabled: boolean;
}) {
  const l = config.link;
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
        "igmp_member",
        "interfaces",
      );
      setInterfaces(Array.isArray(list) ? list : []);
    } catch (error) {
      setIfaceError((error as Error).message);
    } finally {
      setIfaceLoading(false);
    }
  }

  const textField = (
    key: string,
    label: string,
    value: string,
    change: (v: string) => void,
    help: string,
  ) => (
    <label key={key} htmlFor={`igmp-${key}`}>
      {label}
      <input
        id={`igmp-${key}`}
        value={value}
        disabled={disabled}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => change(e.target.value)}
      />
      <span className="field-help">{help}</span>
    </label>
  );

  const patchVxlan = (patch: Partial<IgmpVxlanLink>) => {
    if (l.mode === "owned-vxlan") {
      onChange({ ...config, link: { ...l, ...patch } });
    }
  };

  function numericValue(key: "vni" | "udp_port" | "mtu"): string {
    if (Object.hasOwn(numericDrafts, key)) return numericDrafts[key];
    if (l.mode !== "owned-vxlan") return "";
    return Number.isFinite(l[key]) ? String(l[key]) : "";
  }

  function onNumericChange(key: "vni" | "udp_port" | "mtu", raw: string) {
    setNumericDrafts((prev) => ({ ...prev, [key]: raw }));
    const trimmed = raw.trim();
    if (/^\d+$/.test(trimmed)) {
      patchVxlan({ [key]: Number(trimmed) });
    } else {
      patchVxlan({ [key]: Number.NaN });
    }
  }

  function onNumericBlur(key: "vni" | "udp_port" | "mtu") {
    setNumericDrafts((prev) => {
      if (!Object.hasOwn(prev, key)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  }

  function moveGroup(index: number, direction: number) {
    const groups = [...config.groups];
    [groups[index], groups[index + direction]] = [
      groups[index + direction],
      groups[index],
    ];
    onChange({ ...config, groups });
  }

  return (
    <>
      <div className="igmp-binding-note">
        <strong>持续 Linux 内核组播成员（无应用端口或伪造 ACK）</strong>
        <p>{guideText("igmp.overview.summary")}</p>
      </div>

      <label htmlFor="igmp-link">
        二层链路模式
        <select
          id="igmp-link"
          disabled={disabled}
          value={l.mode}
          onChange={(e) => {
            setNumericDrafts({});
            const result = changeIgmpLink(
              config,
              e.target.value as IgmpLinkMode,
              linkDrafts,
            );
            onLinkDrafts(result.cache);
            onChange(result.config);
          }}
        >
          <option value="docker-bridge">
            {igmpLinkModeLabels["docker-bridge"]}
          </option>
          <option value="host-interface">
            {igmpLinkModeLabels["host-interface"]}
          </option>
          <option value="owned-vxlan">
            {igmpLinkModeLabels["owned-vxlan"]}
          </option>
        </select>
        <span className="field-help">
          各链路编辑在当前页面暂存；保存后完整替换所选 link 分支。
        </span>
      </label>

      {l.mode === "docker-bridge" ? (
        <p className="field-help">
          默认创建受管内部 Docker 桥，源与一次性查询端使用独立 veth，仅为新建专属接口设置
          force_igmp_version=2，不修改宿主机网络或全局 sysctl。
        </p>
      ) : l.mode === "host-interface" ? (
        <>
          <div className="igmp-iface-toolbar">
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
            <div className="igmp-iface-chips">
              {interfaces.map((item) => (
                <button
                  key={item.name}
                  type="button"
                  className="button igmp-iface-chip"
                  disabled={disabled}
                  onClick={() =>
                    onChange({
                      ...config,
                      link: {
                        ...l,
                        interface: item.name,
                        interface_ip:
                          item.ipv4.length === 1
                            ? item.ipv4[0]
                            : l.interface_ip,
                      },
                    })
                  }
                >
                  {item.name} ({item.up ? "UP" : "DOWN"}
                  {item.ipv4.length === 1 ? ` · ${item.ipv4[0]}` : ""})
                </button>
              ))}
            </div>
          )}
          <div className="field-row">
            {textField(
              "interface",
              "目标宿主机接口名",
              l.interface,
              (v) => onChange({ ...config, link: { ...l, interface: v } }),
              "须为实际 UP 以太网接口且仅有唯一主 IPv4；只读不修改宿主机配置。",
            )}
            {textField(
              "interface-ip",
              "目标实际主 IPv4",
              l.interface_ip,
              (v) => onChange({ ...config, link: { ...l, interface_ip: v } }),
              "必须已分配给该接口且无 secondary / 多地址歧义。",
            )}
          </div>
          {textField(
            "peer-interface",
            "本机测试端既有接口（可选）",
            l.peer_interface ?? "",
            (v) =>
              onChange({
                ...config,
                link: { ...l, peer_interface: v === "" ? null : v },
              }),
            "留空为 null 表示仅使用外部查询客户端；填写时须为同宿主机不同的 UP 以太网接口。",
          )}
          <p className="field-help">
            host 模式下实际 force_igmp_version 保持只读，不会为了通过验证改写物理接口或全局参数。
          </p>
        </>
      ) : (
        <>
          <div className="igmp-binding-note">
            <strong>仅管理本项目新建的专属内核 VXLAN 设备</strong>
            <p>
              由本地 root helper（igmp_link.py）按持久化归属回执创建/接管/清理新的 kernel VXLAN
              设备，不为既有手动设备或物理接口改写参数。外层接口与 IP 须按真实宿主机填写。
            </p>
          </div>
          <div className="igmp-iface-toolbar">
            <button
              type="button"
              className="button"
              disabled={disabled || ifaceLoading}
              onClick={() => void refreshInterfaces()}
            >
              {ifaceLoading ? "正在读取宿主机接口…" : "列出宿主机底层接口"}
            </button>
            {ifaceError && (
              <span className="inline-error" role="alert">
                {ifaceError}
              </span>
            )}
          </div>
          {interfaces.length > 0 && (
            <div className="igmp-iface-chips">
              {interfaces.map((item) => (
                <button
                  key={item.name}
                  type="button"
                  className="button igmp-iface-chip"
                  disabled={disabled}
                  onClick={() =>
                    patchVxlan({
                      outer_interface: item.name,
                      local_outer_ip:
                        item.ipv4.length === 1
                          ? item.ipv4[0]
                          : l.local_outer_ip,
                    })
                  }
                >
                  {item.name} ({item.up ? "UP" : "DOWN"}
                  {item.ipv4.length === 1 ? ` · ${item.ipv4[0]}` : ""})
                </button>
              ))}
            </div>
          )}
          {textField(
            "outer-interface",
            "本机外层底层接口",
            l.outer_interface,
            (v) => patchVxlan({ outer_interface: v }),
            "只读预检 UP 以太网、实际分配地址与路由，不修改底层接口。",
          )}
          <div className="field-row">
            {textField(
              "local-outer-ip",
              "本机外层 IPv4",
              l.local_outer_ip,
              (v) => patchVxlan({ local_outer_ip: v }),
              "须已分配在所选外层接口上。",
            )}
            {textField(
              "peer-outer-ip",
              "对端外层 IPv4",
              l.peer_outer_ip,
              (v) => patchVxlan({ peer_outer_ip: v }),
              "须与本机外层 IPv4 不同且经外层接口路由可达。",
            )}
          </div>
          <div className="igmp-field-grid-3">
            {(
              [
                ["vni", "VNI (1–16777215)"],
                ["udp_port", "承载 UDP 端口 (1024–65535)"],
                ["mtu", "VXLAN MTU (576–9000)"],
              ] as const
            ).map(([key, label]) => (
              <label key={key} htmlFor={`igmp-${key}`}>
                {label}
                <input
                  id={`igmp-${key}`}
                  type="text"
                  inputMode="numeric"
                  disabled={disabled}
                  value={numericValue(key)}
                  onChange={(e) => onNumericChange(key, e.currentTarget.value)}
                  onBlur={() => onNumericBlur(key)}
                />
              </label>
            ))}
          </div>
          <span className="field-help">
            承载 UDP 仅用于内核 VXLAN 封装，非 IGMP 应用端口；启动前核验 MTU 不超过底层实际 MTU - 50。
          </span>
          <div className="field-row">
            {textField(
              "local-inner-cidr",
              "本机内层 IPv4/CIDR (/16–/30)",
              l.local_inner_cidr,
              (v) => patchVxlan({ local_inner_cidr: v }),
              "不能与宿主机既有网段、路由或外层地址冲突。",
            )}
            {textField(
              "peer-inner-ip",
              "对端内层 IPv4",
              l.peer_inner_ip,
              (v) => patchVxlan({ peer_inner_ip: v }),
              "须与本机内层同前缀且为不同可用主机地址。",
            )}
          </div>
          <div className="field-row">
            {textField(
              "local-inner-mac",
              "本机内层单播 MAC",
              l.local_inner_mac,
              (v) => patchVxlan({ local_inner_mac: v }),
              "6 字节非零单播 MAC，保存时规范为小写。",
            )}
            {textField(
              "peer-inner-mac",
              "对端内层单播 MAC",
              l.peer_inner_mac,
              (v) => patchVxlan({ peer_inner_mac: v }),
              "须与本机内层 MAC 不同。",
            )}
          </div>
        </>
      )}

      <div className="igmp-group-heading">
        <h3>IPv4 组播成员组（{config.groups.length}/16）</h3>
        <button
          type="button"
          className="button"
          disabled={disabled || config.groups.length >= 16}
          onClick={() =>
            onChange({ ...config, groups: [...config.groups, ""] })
          }
        >
          新增成员组
        </button>
      </div>
      <p className="field-help">
        填写 1～16 个互不相同的规范 239/8 组播地址。General Query 验证全部组；Group-specific Query 仅验证第 1 组。
      </p>
      {config.groups.map((g, index) => (
        <div className="igmp-group-row" key={index}>
          {textField(
            `group-${index}`,
            `成员组 ${index + 1}${index === 0 ? "（Group-specific 首组）" : ""}`,
            g,
            (v) =>
              onChange({
                ...config,
                groups: config.groups.map((x, i) => (i === index ? v : x)),
              }),
            "标准 239.x.x.x 字面地址，不允许重复。",
          )}
          <div className="igmp-group-actions">
            <button
              type="button"
              className="button"
              disabled={disabled || index === 0}
              onClick={() => moveGroup(index, -1)}
            >
              上移 {index + 1}
            </button>
            <button
              type="button"
              className="button"
              disabled={disabled || index === config.groups.length - 1}
              onClick={() => moveGroup(index, 1)}
            >
              下移 {index + 1}
            </button>
            <button
              type="button"
              className="button"
              disabled={disabled || config.groups.length <= 1}
              onClick={() =>
                onChange({
                  ...config,
                  groups: config.groups.filter((_, i) => i !== index),
                })
              }
            >
              删除 {index + 1}
            </button>
          </div>
        </div>
      ))}

      <div className="igmp-summary-note">
        <strong>固定协议画像（wire_profile &amp; query_profile）</strong>
        <p>wire_profile: linux-kernel-igmp-v2 · query_profile: version=2, max_response_code=100 (10 s)</p>
        <p>{guideText("igmp.configuration.schema")}</p>
      </div>
    </>
  );
}
