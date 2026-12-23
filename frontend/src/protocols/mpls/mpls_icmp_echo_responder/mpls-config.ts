import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export const mplsScenarios = [
  "normal",
  "silent",
  "wrong-eth-src",
  "wrong-eth-dst",
  "wrong-ip-src",
  "wrong-ip-dst",
  "wrong-id",
  "wrong-seq",
  "wrong-payload",
  "bad-ip-checksum",
  "bad-icmp-checksum",
  "short-ethernet",
  "short-ipv4",
  "short-icmp",
] as const;

export type MplsScenario = (typeof mplsScenarios)[number];

export type MplsLink =
  | { mode: "docker-bridge" }
  | { mode: "host-interface"; interface: string };

export type MplsConfig = {
  wire_profile: "mpls-single-label-ipv4-icmp-echo";
  link: MplsLink;
  source_mac: string;
  source_ip: string;
  client_mac: string;
  client_ip: string;
  label: number;
  reply_ttl: number;
  scenario: { mode: MplsScenario };
};

export type EthernetInterfaceChoice = {
  name: string;
  mac: string;
  ipv4: string[];
  up: boolean;
};

export const mplsDefaults: MplsConfig = {
  wire_profile: "mpls-single-label-ipv4-icmp-echo",
  link: { mode: "docker-bridge" },
  source_mac: "02:00:00:00:58:20",
  source_ip: "198.18.58.20",
  client_mac: "02:00:00:00:58:10",
  client_ip: "198.18.58.10",
  label: 58,
  reply_ttl: 64,
  scenario: { mode: "normal" },
};

export const mplsLinkModeLabels: Record<MplsLink["mode"], string> =
  lazyGuidanceLabels(() => ({
    "docker-bridge": guideText("mpls.configuration.link_mode.docker_bridge"),
    "host-interface": guideText("mpls.configuration.link_mode.host_interface"),
  }));

export const mplsScenarioLabels: Record<MplsScenario, string> =
  lazyGuidanceLabels(() => ({
    normal: guideText("mpls.configuration.scenario.normal"),
    silent: guideText("mpls.configuration.scenario.silent"),
    "wrong-eth-src": guideText("mpls.configuration.scenario.wrong_eth_src"),
    "wrong-eth-dst": guideText("mpls.configuration.scenario.wrong_eth_dst"),
    "wrong-ip-src": guideText("mpls.configuration.scenario.wrong_ip_src"),
    "wrong-ip-dst": guideText("mpls.configuration.scenario.wrong_ip_dst"),
    "wrong-id": guideText("mpls.configuration.scenario.wrong_id"),
    "wrong-seq": guideText("mpls.configuration.scenario.wrong_seq"),
    "wrong-payload": guideText("mpls.configuration.scenario.wrong_payload"),
    "bad-ip-checksum": guideText("mpls.configuration.scenario.bad_ip_checksum"),
    "bad-icmp-checksum": guideText(
      "mpls.configuration.scenario.bad_icmp_checksum",
    ),
    "short-ethernet": guideText("mpls.configuration.scenario.short_ethernet"),
    "short-ipv4": guideText("mpls.configuration.scenario.short_ipv4"),
    "short-icmp": guideText("mpls.configuration.scenario.short_icmp"),
  }));

export const mplsCaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    ECHO: guideText("mpls.verification.case.echo"),
    TC_TTL: guideText("mpls.verification.case.tc_ttl"),
    PADDING: guideText("mpls.verification.case.padding"),
    INVALID_REQUEST: guideText("mpls.verification.case.invalid_request"),
    ALL: guideText("mpls.verification.case.all"),
    TX_BOUNDARY: guideText("mpls.verification.case.tx_boundary"),
  }),
);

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

function validRoleIp(v: string): boolean {
  if (!validCanonicalIpv4(v)) return false;
  const first = Number(v.split(".")[0]);
  return first > 0 && first < 224 && v !== "255.255.255.255";
}

function validUnicastMac(v: string): boolean {
  return (
    /^(?:[0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}$/.test(v) &&
    v !== "00:00:00:00:00:00" &&
    (parseInt(v.slice(0, 2), 16) & 1) === 0
  );
}

export function isMplsConfig(v: unknown): v is MplsConfig {
  return (
    isObject(v) &&
    hasExactKeys(v, [
      "wire_profile",
      "link",
      "source_mac",
      "source_ip",
      "client_mac",
      "client_ip",
      "label",
      "reply_ttl",
      "scenario",
    ]) &&
    v.wire_profile === "mpls-single-label-ipv4-icmp-echo" &&
    isObject(v.link) &&
    (v.link.mode === "docker-bridge"
      ? hasExactKeys(v.link, ["mode"])
      : v.link.mode === "host-interface" &&
        hasExactKeys(v.link, ["mode", "interface"]) &&
        typeof v.link.interface === "string") &&
    ["source_mac", "source_ip", "client_mac", "client_ip"].every(
      (k) => typeof v[k] === "string",
    ) &&
    typeof v.label === "number" &&
    typeof v.reply_ttl === "number" &&
    isObject(v.scenario) &&
    hasExactKeys(v.scenario, ["mode"]) &&
    typeof v.scenario.mode === "string" &&
    mplsScenarios.includes(v.scenario.mode as MplsScenario)
  );
}

export function validateMplsConfig(c: MplsConfig): void {
  if (!isMplsConfig(c)) {
    throw new Error(
      "MPLS 配置必须为严格 9 字段及合法 link/scenario 分支，不能包含多余字段或 null。",
    );
  }
  if (
    !validUnicastMac(c.source_mac) ||
    !validUnicastMac(c.client_mac) ||
    c.source_mac.toLowerCase() === c.client_mac.toLowerCase()
  ) {
    throw new Error(
      "目标与客户端 MAC 须为两个互异的 6 字节非零单播地址（xx:xx:xx:xx:xx:xx）。",
    );
  }
  if (
    !validRoleIp(c.source_ip) ||
    !validRoleIp(c.client_ip) ||
    c.source_ip === c.client_ip
  ) {
    throw new Error(
      "两个协议角色 IPv4 须为互异的规范非零单播地址，不能是 0/8、组播或全一广播。",
    );
  }
  if (
    c.link.mode === "host-interface" &&
    !/^[A-Za-z0-9_][A-Za-z0-9_.-]{0,14}$/.test(c.link.interface)
  ) {
    throw new Error(
      "宿主机接口名须为 1～15 个 ASCII 字符，以字母/数字/下划线开头，其余仅字母/数字/下划线/点/连字符。",
    );
  }
  if (!Number.isInteger(c.label) || c.label < 16 || c.label > 1_048_575) {
    throw new Error("MPLS label 须为 16～1048575 的整数。");
  }
  if (!Number.isInteger(c.reply_ttl) || c.reply_ttl < 1 || c.reply_ttl > 255) {
    throw new Error("IPv4 回复 TTL 须为 1～255 的整数。");
  }
}

export function normalizeMplsConfig(c: MplsConfig): MplsConfig {
  validateMplsConfig(c);
  return {
    ...c,
    source_mac: c.source_mac.toLowerCase(),
    client_mac: c.client_mac.toLowerCase(),
    link:
      c.link.mode === "docker-bridge"
        ? { mode: "docker-bridge" }
        : { mode: "host-interface", interface: c.link.interface },
    scenario: { mode: c.scenario.mode },
  };
}

export function sameMplsConfig(a: MplsConfig, b: MplsConfig): boolean {
  return (
    a.wire_profile === b.wire_profile &&
    a.link.mode === b.link.mode &&
    (a.link.mode !== "host-interface" ||
      (b.link.mode === "host-interface" &&
        a.link.interface === b.link.interface)) &&
    a.source_mac.toLowerCase() === b.source_mac.toLowerCase() &&
    a.client_mac.toLowerCase() === b.client_mac.toLowerCase() &&
    a.source_ip === b.source_ip &&
    a.client_ip === b.client_ip &&
    Object.is(a.label, b.label) &&
    Object.is(a.reply_ttl, b.reply_ttl) &&
    a.scenario.mode === b.scenario.mode
  );
}

export function changeMplsLink(
  c: MplsConfig,
  mode: MplsLink["mode"],
  cachedInterface = "",
): MplsConfig {
  return {
    ...c,
    link:
      mode === "docker-bridge"
        ? { mode }
        : {
            mode,
            interface:
              c.link.mode === "host-interface"
                ? c.link.interface
                : cachedInterface,
          },
  };
}

export function mplsLinkDescription(c: MplsConfig): string {
  return c.link.mode === "docker-bridge"
    ? "受管内部 Docker 桥（独立 L2 veth）"
    : `宿主机接口 ${c.link.interface}（只读匹配实际 Ethernet/MAC）`;
}

export function mplsDescription(c: unknown): string {
  if (!isMplsConfig(c)) return "MPLS 配置待核对";
  return `${mplsLinkDescription(c)} · 目标 ${c.source_mac} / ${c.source_ip} · 客户端 ${c.client_mac} / ${c.client_ip} · label ${c.label} · TTL ${c.reply_ttl} · ${c.scenario.mode}`;
}

export function mplsReportLabel(method: string, c: unknown): string {
  if (!isMplsConfig(c)) return method;
  const caseLabel =
    method === "ALL"
      ? "全量 8 项"
      : method === "TX_BOUNDARY"
        ? "发送边界 6 项"
        : mplsCaseLabels[method] || method;
  return `${c.scenario.mode} · ${c.link.mode} · ${caseLabel}`;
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
