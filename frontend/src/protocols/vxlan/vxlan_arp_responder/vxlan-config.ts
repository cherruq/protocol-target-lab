import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export const vxlanModes = [
  "normal",
  "silent",
  "wrong-vni",
  "clear-i",
  "wrong-eth-dst",
  "wrong-sha",
  "wrong-spa",
  "wrong-tha",
  "wrong-tpa",
  "short-header",
  "short-arp",
] as const;

export type VxlanMode = (typeof vxlanModes)[number];

export type VxlanConfig = {
  wire_profile: "vxlan-ipv4-arp";
  bind_ip: string;
  port: number;
  peer_ip: string;
  peer_port: number;
  source_port: number;
  vni: number;
  inner_ip: string;
  inner_mac: string;
  requester_ip: string;
  requester_mac: string;
  reply_padding: 0 | 18;
  scenario: { mode: VxlanMode };
};

export const vxlanDefaults: VxlanConfig = {
  wire_profile: "vxlan-ipv4-arp",
  bind_ip: "127.0.0.1",
  port: 4789,
  peer_ip: "127.0.0.2",
  peer_port: 4789,
  source_port: 55029,
  vni: 1000,
  inner_ip: "198.18.0.20",
  inner_mac: "02:00:00:00:00:20",
  requester_ip: "198.18.0.10",
  requester_mac: "02:00:00:00:00:10",
  reply_padding: 0,
  scenario: { mode: "normal" },
};

export const vxlanModeLabels: Record<VxlanMode, string> = lazyGuidanceLabels(
  () => ({
    normal: guideText("vxlan.configuration.mode.normal"),
    silent: guideText("vxlan.configuration.mode.silent"),
    "wrong-vni": guideText("vxlan.configuration.mode.wrong_vni"),
    "clear-i": guideText("vxlan.configuration.mode.clear_i"),
    "wrong-eth-dst": guideText("vxlan.configuration.mode.wrong_eth_dst"),
    "wrong-sha": guideText("vxlan.configuration.mode.wrong_sha"),
    "wrong-spa": guideText("vxlan.configuration.mode.wrong_spa"),
    "wrong-tha": guideText("vxlan.configuration.mode.wrong_tha"),
    "wrong-tpa": guideText("vxlan.configuration.mode.wrong_tpa"),
    "short-header": guideText("vxlan.configuration.mode.short_header"),
    "short-arp": guideText("vxlan.configuration.mode.short_arp"),
  }),
);

export const vxlanCaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    ARP: guideText("vxlan.verification.case.arp"),
    RESERVED_BITS: guideText("vxlan.verification.case.reserved_bits"),
    REQUEST_THA: guideText("vxlan.verification.case.request_tha"),
    INVALID_REQUEST: guideText("vxlan.verification.case.invalid_request"),
    ALL: guideText("vxlan.verification.case.all"),
  }),
);

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) return false;
  return parts.every((part) => {
    if (!/^(?:0|[1-9][0-9]{0,2})$/.test(part)) return false;
    const n = Number(part);
    return n >= 0 && n <= 255;
  });
}

function object(v: unknown): v is Record<string, unknown> {
  return Boolean(v && typeof v === "object" && !Array.isArray(v));
}

function exactKeys(v: Record<string, unknown>, expected: string[]): boolean {
  return (
    Object.keys(v).length === expected.length &&
    Object.keys(v).every((k) => expected.includes(k))
  );
}

export function isVxlanConfig(v: unknown): v is VxlanConfig {
  return (
    object(v) &&
    exactKeys(v, [
      "wire_profile",
      "bind_ip",
      "port",
      "peer_ip",
      "peer_port",
      "source_port",
      "vni",
      "inner_ip",
      "inner_mac",
      "requester_ip",
      "requester_mac",
      "reply_padding",
      "scenario",
    ]) &&
    v.wire_profile === "vxlan-ipv4-arp" &&
    [
      "bind_ip",
      "peer_ip",
      "inner_ip",
      "inner_mac",
      "requester_ip",
      "requester_mac",
    ].every((k) => typeof v[k] === "string") &&
    ["port", "peer_port", "source_port", "vni"].every(
      (k) => typeof v[k] === "number",
    ) &&
    (v.reply_padding === 0 || v.reply_padding === 18) &&
    object(v.scenario) &&
    exactKeys(v.scenario, ["mode"]) &&
    typeof v.scenario.mode === "string" &&
    vxlanModes.includes(v.scenario.mode as VxlanMode)
  );
}

function unicastIpv4(ip: string, allowZero = false): boolean {
  if (!validIpv4(ip)) return false;
  if (ip === "0.0.0.0") return allowZero;
  const first = Number(ip.split(".")[0]);
  return (
    first > 0 && !(first >= 224 && first <= 239) && ip !== "255.255.255.255"
  );
}

function unicastMac(value: string): boolean {
  return (
    /^(?:[0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}$/.test(value) &&
    value !== "00:00:00:00:00:00" &&
    (parseInt(value.slice(0, 2), 16) & 1) === 0
  );
}

export function validateVxlanConfig(c: VxlanConfig): void {
  if (!isVxlanConfig(c)) {
    throw new Error(
      "VXLAN 配置必须包含固定 profile、完整 13 项字段、合法补齐值与唯一 mode 场景，不能含额外字段。",
    );
  }
  if (!unicastIpv4(c.bind_ip) || !unicastIpv4(c.peer_ip)) {
    throw new Error(
      "外层绑定地址与固定对端地址须为明确单播 IPv4（不能为 0/8、组播或广播地址）。",
    );
  }
  if (
    !unicastIpv4(c.inner_ip) ||
    !unicastIpv4(c.requester_ip, true) ||
    c.inner_ip === c.requester_ip
  ) {
    throw new Error(
      "内层目标 IP 须为非零单播；请求者 IP 可为 0.0.0.0（ARP probe），但两者不能相同。",
    );
  }
  for (const [key, low, high, label] of [
    ["port", 1, 65535, "目标接收端口"],
    ["peer_port", 1, 65535, "固定对端接收端口"],
    ["source_port", 49152, 65535, "目标发送源端口"],
    ["vni", 0, 16777215, "VNI"],
  ] as const) {
    if (!Number.isInteger(c[key]) || c[key] < low || c[key] > high) {
      throw new Error(`${label}须为 ${low}～${high} 之间的整数。`);
    }
  }
  if (c.port === c.source_port) {
    throw new Error("目标接收端口与目标发送源端口必须不同。");
  }
  if (
    c.bind_ip === c.peer_ip &&
    (c.peer_port === c.port || c.peer_port === c.source_port)
  ) {
    throw new Error(
      "外层 IP 相同时，目标接收、目标发送源与对端接收三个端口必须互不相同。",
    );
  }
  if (
    !unicastMac(c.inner_mac) ||
    !unicastMac(c.requester_mac) ||
    c.inner_mac.toLowerCase() === c.requester_mac.toLowerCase()
  ) {
    throw new Error(
      "目标与请求者 MAC 须为两个不同的非零单播地址，使用六组完整十六进制字节；保存时规范为小写。",
    );
  }
}

/** Canonicalization matches manager save/hash semantics; no other address or field is rewritten. */
export function normalizeVxlanConfig(c: VxlanConfig): VxlanConfig {
  validateVxlanConfig(c);
  return {
    ...c,
    inner_mac: c.inner_mac.toLowerCase(),
    requester_mac: c.requester_mac.toLowerCase(),
    scenario: { mode: c.scenario.mode },
  };
}

export function sameVxlanConfig(a: VxlanConfig, b: VxlanConfig): boolean {
  return (
    a.wire_profile === b.wire_profile &&
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.peer_ip === b.peer_ip &&
    a.peer_port === b.peer_port &&
    a.source_port === b.source_port &&
    a.vni === b.vni &&
    a.inner_ip === b.inner_ip &&
    a.inner_mac.toLowerCase() === b.inner_mac.toLowerCase() &&
    a.requester_ip === b.requester_ip &&
    a.requester_mac.toLowerCase() === b.requester_mac.toLowerCase() &&
    a.reply_padding === b.reply_padding &&
    a.scenario.mode === b.scenario.mode
  );
}

export function vxlanDescription(c: VxlanConfig): string {
  return `UDP ${c.bind_ip}:${c.port} → ${c.peer_ip}:${c.peer_port}（源端口 ${c.source_port}） · VNI ${c.vni} · 目标 ${c.inner_ip}/${c.inner_mac.toLowerCase()} · 请求者 ${c.requester_ip}/${c.requester_mac.toLowerCase()} · 内层 ${42 + c.reply_padding}B / UDP ${50 + c.reply_padding}B · ${vxlanModeLabels[c.scenario.mode]}`;
}

export function vxlanReportLabel(method: string, c: VxlanConfig): string {
  return method === "ALL"
    ? `${c.scenario.mode} 当前模式全量（8 项）`
    : vxlanCaseLabels[method] || method;
}
