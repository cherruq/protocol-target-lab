import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type IgmpBridgeLink = { mode: "docker-bridge" };
export type IgmpHostLink = {
  mode: "host-interface";
  interface: string;
  interface_ip: string;
  peer_interface: string | null;
};
export type IgmpVxlanLink = {
  mode: "owned-vxlan";
  outer_interface: string;
  local_outer_ip: string;
  peer_outer_ip: string;
  vni: number;
  udp_port: number;
  mtu: number;
  local_inner_cidr: string;
  local_inner_mac: string;
  peer_inner_ip: string;
  peer_inner_mac: string;
};

export type IgmpLink = IgmpBridgeLink | IgmpHostLink | IgmpVxlanLink;
export type IgmpLinkMode = IgmpLink["mode"];
export type IgmpLinkDrafts = Partial<{
  [M in IgmpLinkMode]: Extract<IgmpLink, { mode: M }>;
}>;

export type IgmpConfig = {
  wire_profile: "linux-kernel-igmp-v2";
  link: IgmpLink;
  groups: string[];
  query_profile: { version: 2; max_response_code: 100 };
};

export type EthernetInterfaceChoice = {
  name: string;
  mac: string;
  ipv4: string[];
  up: boolean;
};

export const igmpDefaults: IgmpConfig = {
  wire_profile: "linux-kernel-igmp-v2",
  link: { mode: "docker-bridge" },
  groups: ["239.192.19.1"],
  query_profile: { version: 2, max_response_code: 100 },
};

/** Example values are never discovery of an existing target or peer interface. */
export const igmpHostExample: IgmpHostLink = {
  mode: "host-interface",
  interface: "eth0",
  interface_ip: "192.0.2.20",
  peer_interface: null,
};

export const igmpVxlanExample: IgmpVxlanLink = {
  mode: "owned-vxlan",
  outer_interface: "eth0",
  local_outer_ip: "192.0.2.20",
  peer_outer_ip: "192.0.2.10",
  vni: 1919,
  udp_port: 47895,
  mtu: 1400,
  local_inner_cidr: "198.18.19.20/24",
  local_inner_mac: "02:00:00:00:19:20",
  peer_inner_ip: "198.18.19.10",
  peer_inner_mac: "02:00:00:00:19:10",
};

function isObject(v: unknown): v is Record<string, unknown> {
  return !!v && typeof v === "object" && !Array.isArray(v);
}

function hasExactKeys(v: Record<string, unknown>, expected: string[]) {
  return (
    Object.keys(v).length === expected.length &&
    expected.every((k) => Object.hasOwn(v, k))
  );
}

export function validCanonicalIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) return false;
  for (const part of parts) {
    if (!/^(?:0|[1-9]\d{0,2})$/.test(part)) return false;
    const num = Number(part);
    if (num < 0 || num > 255) return false;
  }
  return true;
}

function validInterface(v: string) {
  return /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,14}$/.test(v);
}

function validUnicastIp(v: string) {
  if (!validCanonicalIpv4(v)) return false;
  const first = Number(v.split(".")[0]);
  return first > 0 && first < 224 && v !== "255.255.255.255";
}

function validUnicastMac(v: string) {
  return (
    /^(?:[0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}$/.test(v) &&
    v !== "00:00:00:00:00:00" &&
    !(parseInt(v.slice(0, 2), 16) & 1)
  );
}

function validInt(v: number, min: number, max: number) {
  return Number.isInteger(v) && v >= min && v <= max;
}

function ipNumber(v: string) {
  return v.split(".").reduce((n, p) => n * 256 + Number(p), 0);
}

export function isIgmpLink(v: unknown): v is IgmpLink {
  if (!isObject(v)) return false;
  if (v.mode === "docker-bridge") return hasExactKeys(v, ["mode"]);
  if (v.mode === "host-interface") {
    return (
      hasExactKeys(v, ["mode", "interface", "interface_ip", "peer_interface"]) &&
      typeof v.interface === "string" &&
      typeof v.interface_ip === "string" &&
      (v.peer_interface === null || typeof v.peer_interface === "string")
    );
  }
  if (v.mode === "owned-vxlan") {
    return (
      hasExactKeys(v, [
        "mode",
        "outer_interface",
        "local_outer_ip",
        "peer_outer_ip",
        "vni",
        "udp_port",
        "mtu",
        "local_inner_cidr",
        "local_inner_mac",
        "peer_inner_ip",
        "peer_inner_mac",
      ]) &&
      [
        "outer_interface",
        "local_outer_ip",
        "peer_outer_ip",
        "local_inner_cidr",
        "local_inner_mac",
        "peer_inner_ip",
        "peer_inner_mac",
      ].every((k) => typeof v[k] === "string") &&
      ["vni", "udp_port", "mtu"].every((k) => typeof v[k] === "number")
    );
  }
  return false;
}

export function isIgmpConfig(v: unknown): v is IgmpConfig {
  return (
    isObject(v) &&
    hasExactKeys(v, ["wire_profile", "link", "groups", "query_profile"]) &&
    v.wire_profile === "linux-kernel-igmp-v2" &&
    isIgmpLink(v.link) &&
    Array.isArray(v.groups) &&
    v.groups.every((g) => typeof g === "string") &&
    isObject(v.query_profile) &&
    hasExactKeys(v.query_profile, ["version", "max_response_code"]) &&
    v.query_profile.version === 2 &&
    v.query_profile.max_response_code === 100
  );
}

export function validateIgmpConfig(c: IgmpConfig): void {
  if (!isIgmpConfig(c)) {
    throw new Error(
      "IGMP 必须为严格 4 字段、完整 link 分支及固定 query_profile（v2 / MRT 100），不能包含多余字段。",
    );
  }
  if (
    c.groups.length < 1 ||
    c.groups.length > 16 ||
    new Set(c.groups).size !== c.groups.length ||
    c.groups.some((g) => !validCanonicalIpv4(g) || !g.startsWith("239."))
  ) {
    throw new Error(
      "成员组须为 1～16 个互不相同的规范 239/8 IPv4 组播地址；顺序保留，特定组查询仅验证第一组。",
    );
  }
  const l = c.link;
  if (l.mode === "host-interface") {
    if (!validInterface(l.interface) || !validUnicastIp(l.interface_ip)) {
      throw new Error(
        "填写目标实际接口名（1～15 ASCII 字符）和非零单播 IPv4；启动要求 UP Ethernet 且仅有唯一主地址匹配。",
      );
    }
    if (
      l.peer_interface !== null &&
      (!validInterface(l.peer_interface) || l.peer_interface === l.interface)
    ) {
      throw new Error(
        "内置测试端须显式指定不同的有效本机接口名；留空为 null，仅提供外部客户端模板。",
      );
    }
  }
  if (l.mode === "owned-vxlan") {
    if (
      !validInterface(l.outer_interface) ||
      !validUnicastIp(l.local_outer_ip) ||
      !validUnicastIp(l.peer_outer_ip) ||
      l.local_outer_ip === l.peer_outer_ip
    ) {
      throw new Error(
        "VXLAN 外层需填写有效本机接口及两个互不相同的非零单播 IPv4。",
      );
    }
    if (
      !validInt(l.vni, 1, 16777215) ||
      !validInt(l.udp_port, 1024, 65535) ||
      !validInt(l.mtu, 576, 9000)
    ) {
      throw new Error(
        "VNI 须为 1～16777215、承载 UDP 1024～65535、MTU 576～9000（启动另核对不超过底层 MTU-50）。",
      );
    }
    const parts = l.local_inner_cidr.split("/");
    const prefix = Number(parts[1]);
    if (
      parts.length !== 2 ||
      !/^(?:1[6-9]|2[0-9]|30)$/.test(parts[1]) ||
      !validUnicastIp(parts[0]) ||
      !validUnicastIp(l.peer_inner_ip)
    ) {
      throw new Error(
        "内层需规范本地 IPv4/CIDR（/16～/30）及同网段 peer_inner_ip。",
      );
    }
    const local = ipNumber(parts[0]);
    const peer = ipNumber(l.peer_inner_ip);
    const size = 2 ** (32 - prefix);
    const network = Math.floor(local / size) * size;
    if (
      local === peer ||
      local === network ||
      local === network + size - 1 ||
      peer <= network ||
      peer >= network + size - 1 ||
      [parts[0], l.peer_inner_ip].some(
        (ip) => ip === l.local_outer_ip || ip === l.peer_outer_ip,
      )
    ) {
      throw new Error(
        "内层两端须为同前缀两个不同的可用主机地址，不可为网络/广播地址或外层地址。",
      );
    }
    if (
      !validUnicastMac(l.local_inner_mac) ||
      !validUnicastMac(l.peer_inner_mac) ||
      l.local_inner_mac.toLowerCase() === l.peer_inner_mac.toLowerCase()
    ) {
      throw new Error("VXLAN 内层 MAC 须为两个不同的非零单播 6 字节地址。");
    }
  }
}

export function normalizeIgmpConfig(c: IgmpConfig): IgmpConfig {
  validateIgmpConfig(c);
  return {
    ...c,
    groups: [...c.groups],
    query_profile: { ...c.query_profile },
    link:
      c.link.mode === "owned-vxlan"
        ? {
            ...c.link,
            local_inner_mac: c.link.local_inner_mac.toLowerCase(),
            peer_inner_mac: c.link.peer_inner_mac.toLowerCase(),
          }
        : { ...c.link },
  };
}

function stable(v: unknown): unknown {
  return Array.isArray(v)
    ? v.map(stable)
    : isObject(v)
      ? Object.fromEntries(
          Object.keys(v)
            .sort()
            .map((k) => [k, stable(v[k])]),
        )
      : v;
}

export function sameIgmpConfig(a: IgmpConfig, b: IgmpConfig): boolean {
  try {
    return (
      JSON.stringify(stable(normalizeIgmpConfig(a))) ===
      JSON.stringify(stable(normalizeIgmpConfig(b)))
    );
  } catch {
    return false;
  }
}

export function changeIgmpLink(
  c: IgmpConfig,
  mode: IgmpLinkMode,
  cache: IgmpLinkDrafts,
): { config: IgmpConfig; cache: IgmpLinkDrafts } {
  const nextCache = { ...cache, [c.link.mode]: structuredClone(c.link) };
  const link: IgmpLink =
    nextCache[mode] ??
    (mode === "docker-bridge"
      ? { mode }
      : mode === "host-interface"
        ? { ...igmpHostExample, interface: "", interface_ip: "" }
        : {
            ...igmpVxlanExample,
            outer_interface: "",
            local_outer_ip: "",
            peer_outer_ip: "",
          });
  return { config: { ...c, link: structuredClone(link) }, cache: nextCache };
}

export const igmpLinkModeLabels = lazyGuidanceLabels(() => ({
  "docker-bridge": guideText("igmp.configuration.link_mode.docker_bridge"),
  "host-interface": guideText("igmp.configuration.link_mode.host_interface"),
  "owned-vxlan": guideText("igmp.configuration.link_mode.owned_vxlan"),
}));

export const igmpCaseLabels: Record<string, string> = lazyGuidanceLabels(() => ({
  GENERAL_QUERY: guideText("igmp.verification.case.general_query"),
  GROUP_QUERY: guideText("igmp.verification.case.group_query"),
  ALL: guideText("igmp.verification.case.all"),
}));

export function igmpLinkDescription(c: IgmpConfig): string {
  const l = c.link;
  if (l.mode === "docker-bridge") {
    return "受管内部 Docker 桥（独立 L2 · 专属接口 force_igmp_version=2）";
  }
  if (l.mode === "host-interface") {
    const peer = l.peer_interface
      ? `本机查询接口 ${l.peer_interface}`
      : "仅外部查询客户端（peer_interface=null）";
    return `宿主机接口 ${l.interface} (${l.interface_ip}) · ${peer}`;
  }
  return `专属内核 VXLAN VNI ${l.vni} · UDP ${l.udp_port} · 内层 ${l.local_inner_cidr}`;
}

export function igmpDescription(c: IgmpConfig): string {
  return `${igmpLinkDescription(c)} · ${c.groups.length} 组 [${c.groups.join(", ")}] · 特定组首组 ${c.groups[0]}`;
}

export function igmpReportLabel(method: string, snapshot: unknown): string {
  if (!isIgmpConfig(snapshot)) return method;
  const label =
    method === "ALL"
      ? "全量查询"
      : method === "GENERAL_QUERY"
        ? "通用查询"
        : "特定组查询";
  return `${label} · ${snapshot.groups.length} 组（首组 ${snapshot.groups[0]}）· ${snapshot.link.mode}`;
}

export function igmpBuiltinConfigured(c: IgmpConfig): boolean {
  return c.link.mode !== "host-interface" || c.link.peer_interface !== null;
}

export function igmpPlannedCounts(
  method: string,
  groups: number,
): { checks: number; queries: number; reports: number } | null {
  if (!Number.isInteger(groups) || groups < 1 || groups > 16) return null;
  if (method === "GENERAL_QUERY") {
    return { checks: 2, queries: 2, reports: 2 * groups };
  }
  if (method === "GROUP_QUERY") {
    return { checks: 2, queries: 2, reports: 2 };
  }
  if (method === "ALL") {
    return { checks: 4, queries: 4, reports: 2 * groups + 2 };
  }
  return null;
}

export function quoteShellCommand(argv: unknown): string | null {
  if (!Array.isArray(argv) || argv.length === 0) return null;
  const parts: string[] = [];
  for (const item of argv) {
    if (typeof item !== "string") return null;
    if (/^[A-Za-z0-9_./:=+-]+$/.test(item)) {
      parts.push(item);
    } else {
      parts.push(`'${item.replace(/'/g, "'\"'\"'")}'`);
    }
  }
  return parts.join(" ");
}

export function boundedPreview(value: unknown, limit = 16384) {
  const text = JSON.stringify(value, null, 2) || "";
  return {
    text: text.slice(0, limit),
    truncated: text.length > limit,
    originalCharacters: text.length,
  };
}
