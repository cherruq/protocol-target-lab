import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export const profinetNScenarios = [
  "good",
  "wrong-seq",
  "bad-tlv",
  "wrong-port",
  "old-seq-first",
] as const;

export const profinetFScenarios = [
  "good",
  "wrong-seq",
  "missing-follow-up",
  "bad-tlv",
  "wrong-port",
  "old-seq-first",
  "truncated-follow-up",
  "follow-up-reserved",
  "follow-up-padding",
  "follow-up-duplicate-port",
  "follow-up-bad-end",
] as const;

export type ProfinetNScenario = (typeof profinetNScenarios)[number];
export type ProfinetFScenario = (typeof profinetFScenarios)[number];
export type ProfinetIpSuite = { ip: string; netmask: string; gateway: string };

export type ProfinetConfig = {
  wire_profile: "pnet-dcp-ptcp-lab-v1";
  link: { mode: "owned-data-l2" };
  test_peer_mac: string;
  dcp: {
    mac: string;
    initial_station_name: string;
    initial_ip_suite: ProfinetIpSuite;
  };
  ptcp_n: { mac: string; scenario: { mode: ProfinetNScenario } };
  ptcp_f: {
    mac: string;
    scenario: { mode: ProfinetFScenario };
    truncated_follow_up_size: number;
  };
};

export const profinetDefaults: ProfinetConfig = {
  wire_profile: "pnet-dcp-ptcp-lab-v1",
  link: { mode: "owned-data-l2" },
  test_peer_mac: "02:00:00:00:86:10",
  dcp: {
    mac: "02:00:00:00:86:20",
    initial_station_name: "protocol-target-lab-profinet",
    initial_ip_suite: {
      ip: "198.18.86.20",
      netmask: "255.255.255.0",
      gateway: "0.0.0.0",
    },
  },
  ptcp_n: { mac: "02:00:00:00:86:21", scenario: { mode: "good" } },
  ptcp_f: {
    mac: "02:00:00:00:86:22",
    scenario: { mode: "good" },
    truncated_follow_up_size: 37,
  },
};

export const profinetScenarioLabels: Record<ProfinetFScenario, string> =
  lazyGuidanceLabels(() => ({
    good: guideText("profinet.configuration.scenario.good"),
    "wrong-seq": guideText("profinet.configuration.scenario.wrong_seq"),
    "missing-follow-up": guideText(
      "profinet.configuration.scenario.missing_follow_up",
    ),
    "bad-tlv": guideText("profinet.configuration.scenario.bad_tlv"),
    "wrong-port": guideText("profinet.configuration.scenario.wrong_port"),
    "old-seq-first": guideText("profinet.configuration.scenario.old_seq_first"),
    "truncated-follow-up": guideText(
      "profinet.configuration.scenario.truncated_follow_up",
    ),
    "follow-up-reserved": guideText(
      "profinet.configuration.scenario.follow_up_reserved",
    ),
    "follow-up-padding": guideText(
      "profinet.configuration.scenario.follow_up_padding",
    ),
    "follow-up-duplicate-port": guideText(
      "profinet.configuration.scenario.follow_up_duplicate_port",
    ),
    "follow-up-bad-end": guideText(
      "profinet.configuration.scenario.follow_up_bad_end",
    ),
  }));

export const profinetCaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    ALL: guideText("profinet.verification.case.all"),
    DCP_READ: guideText("profinet.verification.case.dcp_read"),
    PTCP_N_DELAY: guideText("profinet.verification.case.ptcp_n_delay"),
    PTCP_F_DELAY: guideText("profinet.verification.case.ptcp_f_delay"),
    PTCP_SYNC: guideText("profinet.verification.case.ptcp_sync"),
    PTCP_SYNC_FOLLOW_UP: guideText(
      "profinet.verification.case.ptcp_sync_follow_up",
    ),
    PTCP_ANNOUNCE: guideText("profinet.verification.case.ptcp_announce"),
    DCP_WRITE_STATION_TEMP: guideText(
      "profinet.verification.case.dcp_write_station_temp",
    ),
    DCP_WRITE_IP_TEMP: guideText(
      "profinet.verification.case.dcp_write_ip_temp",
    ),
    DCP_SIGNAL: guideText("profinet.verification.case.dcp_signal"),
  }),
);

function isObject(v: unknown): v is Record<string, unknown> {
  return !!v && typeof v === "object" && !Array.isArray(v);
}

function exactKeys(v: Record<string, unknown>, expected: string[]) {
  const actual = Object.keys(v);
  return (
    actual.length === expected.length &&
    actual.every((k) => expected.includes(k))
  );
}

export function validCanonicalIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) return false;
  return parts.every((part) => {
    if (!/^(?:0|[1-9]\d{0,2})$/.test(part)) return false;
    const n = Number(part);
    return Number.isInteger(n) && n >= 0 && n <= 255;
  });
}

export function isProfinetIpSuite(v: unknown): v is ProfinetIpSuite {
  return (
    isObject(v) &&
    exactKeys(v, ["ip", "netmask", "gateway"]) &&
    ["ip", "netmask", "gateway"].every((k) => typeof v[k] === "string")
  );
}

export function isProfinetConfig(v: unknown): v is ProfinetConfig {
  return (
    isObject(v) &&
    exactKeys(v, [
      "wire_profile",
      "link",
      "test_peer_mac",
      "dcp",
      "ptcp_n",
      "ptcp_f",
    ]) &&
    v.wire_profile === "pnet-dcp-ptcp-lab-v1" &&
    isObject(v.link) &&
    exactKeys(v.link, ["mode"]) &&
    v.link.mode === "owned-data-l2" &&
    typeof v.test_peer_mac === "string" &&
    isObject(v.dcp) &&
    exactKeys(v.dcp, ["mac", "initial_station_name", "initial_ip_suite"]) &&
    typeof v.dcp.mac === "string" &&
    typeof v.dcp.initial_station_name === "string" &&
    isProfinetIpSuite(v.dcp.initial_ip_suite) &&
    isObject(v.ptcp_n) &&
    exactKeys(v.ptcp_n, ["mac", "scenario"]) &&
    typeof v.ptcp_n.mac === "string" &&
    isObject(v.ptcp_n.scenario) &&
    exactKeys(v.ptcp_n.scenario, ["mode"]) &&
    typeof v.ptcp_n.scenario.mode === "string" &&
    profinetNScenarios.includes(v.ptcp_n.scenario.mode as ProfinetNScenario) &&
    isObject(v.ptcp_f) &&
    exactKeys(v.ptcp_f, ["mac", "scenario", "truncated_follow_up_size"]) &&
    typeof v.ptcp_f.mac === "string" &&
    isObject(v.ptcp_f.scenario) &&
    exactKeys(v.ptcp_f.scenario, ["mode"]) &&
    typeof v.ptcp_f.scenario.mode === "string" &&
    profinetFScenarios.includes(v.ptcp_f.scenario.mode as ProfinetFScenario) &&
    typeof v.ptcp_f.truncated_follow_up_size === "number"
  );
}

export function validProfinetInitialName(v: string) {
  const labels = v.split(".");
  return (
    v.length >= 1 &&
    v.length <= 240 &&
    labels.every(
      (l) =>
        l.length >= 1 &&
        l.length <= 63 &&
        /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/.test(l),
    ) &&
    !/^port-\d{3}(?:-\d{5})?$/.test(labels[0]) &&
    !(labels.length === 4 && labels.every((l) => /^\d+$/.test(l)))
  );
}

function ipNumber(v: string) {
  return v.split(".").reduce((a, b) => a * 256 + Number(b), 0) >>> 0;
}

function unicastIpv4(n: number) {
  const first = n >>> 24;
  return first > 0 && first < 224 && first !== 127;
}

export function validateProfinetIpSuite(s: ProfinetIpSuite): void {
  if (
    !isProfinetIpSuite(s) ||
    ![s.ip, s.netmask, s.gateway].every(validCanonicalIpv4)
  ) {
    throw new Error("初始 IP 套件中的 IP、掩码与网关均须为标准点分十进制 IPv4。");
  }
  const i = ipNumber(s.ip);
  const m = ipNumber(s.netmask);
  const g = ipNumber(s.gateway);
  if (i === 0 && m === 0 && g === 0) return;
  const h = ~m >>> 0;
  if (!unicastIpv4(i) || m === 0 || ((h + 1) & h) !== 0) {
    throw new Error(
      "初始 IP 套件需使用全零（未配置）或非环回单播 IPv4 与连续 /1..30 掩码。",
    );
  }
  const host = (i & h) >>> 0;
  if (host === 0 || host === h) {
    throw new Error(
      "初始 IP 不能为子网网络地址或广播地址（/31、/32 无合法原生主机地址）。",
    );
  }
  if (
    g !== 0 &&
    (!unicastIpv4(g) ||
      (g & m) >>> 0 !== (i & m) >>> 0 ||
      (g & h) === 0 ||
      (g & h) >>> 0 === h)
  ) {
    throw new Error("初始网关必须为 0.0.0.0 或同子网合法单播主机地址。");
  }
}

function validUnicastMac(v: string) {
  return (
    /^(?:[a-fA-F0-9]{2}:){5}[a-fA-F0-9]{2}$/.test(v) &&
    v !== "00:00:00:00:00:00" &&
    (parseInt(v.slice(0, 2), 16) & 1) === 0
  );
}

export function validateProfinetConfig(c: ProfinetConfig): void {
  if (!isProfinetConfig(c)) {
    throw new Error("PROFINET 配置结构不完整或包含非法字段。");
  }
  const macs = [c.test_peer_mac, c.dcp.mac, c.ptcp_n.mac, c.ptcp_f.mac];
  if (
    !macs.every(validUnicastMac) ||
    new Set(macs.map((m) => m.toLowerCase())).size !== 4
  ) {
    throw new Error(
      "四个角色 MAC（test_peer_mac、DCP、PTCP-N、PTCP-F）须为互异非零单播 MAC。",
    );
  }
  if (!validProfinetInitialName(c.dcp.initial_station_name)) {
    throw new Error(
      "DCP 初始站名须为 1～240 字节小写 DNS 标签，且禁止四段纯数字或 port-NNN / port-NNN-NNNNN 保留前缀。",
    );
  }
  validateProfinetIpSuite(c.dcp.initial_ip_suite);
  if (
    !Number.isInteger(c.ptcp_f.truncated_follow_up_size) ||
    c.ptcp_f.truncated_follow_up_size < 16 ||
    c.ptcp_f.truncated_follow_up_size > 45
  ) {
    throw new Error("PTCP-F FollowUp 截断长度必须为 16～45 之间的整数。");
  }
}

export function normalizeProfinetConfig(c: ProfinetConfig): ProfinetConfig {
  validateProfinetConfig(c);
  return {
    ...c,
    link: { mode: "owned-data-l2" },
    test_peer_mac: c.test_peer_mac.toLowerCase(),
    dcp: {
      ...c.dcp,
      mac: c.dcp.mac.toLowerCase(),
      initial_ip_suite: { ...c.dcp.initial_ip_suite },
    },
    ptcp_n: {
      mac: c.ptcp_n.mac.toLowerCase(),
      scenario: { mode: c.ptcp_n.scenario.mode },
    },
    ptcp_f: {
      mac: c.ptcp_f.mac.toLowerCase(),
      scenario: { mode: c.ptcp_f.scenario.mode },
      truncated_follow_up_size: c.ptcp_f.truncated_follow_up_size,
    },
  };
}

export function sameProfinetConfig(a: ProfinetConfig, b: ProfinetConfig) {
  return (
    a.wire_profile === b.wire_profile &&
    a.link.mode === b.link.mode &&
    a.test_peer_mac.toLowerCase() === b.test_peer_mac.toLowerCase() &&
    a.dcp.mac.toLowerCase() === b.dcp.mac.toLowerCase() &&
    a.ptcp_n.mac.toLowerCase() === b.ptcp_n.mac.toLowerCase() &&
    a.ptcp_f.mac.toLowerCase() === b.ptcp_f.mac.toLowerCase() &&
    a.dcp.initial_station_name === b.dcp.initial_station_name &&
    (["ip", "netmask", "gateway"] as const).every(
      (k) => a.dcp.initial_ip_suite[k] === b.dcp.initial_ip_suite[k],
    ) &&
    a.ptcp_n.scenario.mode === b.ptcp_n.scenario.mode &&
    a.ptcp_f.scenario.mode === b.ptcp_f.scenario.mode &&
    Object.is(
      a.ptcp_f.truncated_follow_up_size,
      b.ptcp_f.truncated_follow_up_size,
    )
  );
}

export function profinetDescription(value: unknown) {
  if (!isProfinetConfig(value)) return "PROFINET 配置待确认";
  return `DCP ${value.dcp.mac}（初值 ${value.dcp.initial_station_name} / ${value.dcp.initial_ip_suite.ip}） · PTCP-N ${value.ptcp_n.mac} (${value.ptcp_n.scenario.mode}) · PTCP-F ${value.ptcp_f.mac} (${value.ptcp_f.scenario.mode}, FU=${value.ptcp_f.truncated_follow_up_size}B)`;
}

export function profinetReportLabel(method: string, snapshot: unknown) {
  const label = profinetCaseLabels[method] || method;
  if (!isProfinetConfig(snapshot)) return label;
  return `DCP / PTCP-N:${snapshot.ptcp_n.scenario.mode} / PTCP-F:${snapshot.ptcp_f.scenario.mode} · ${label}`;
}

export function quoteShellCommand(argv: unknown): string | null {
  if (!Array.isArray(argv) || !argv.length) return null;
  if (!argv.every((item) => typeof item === "string")) return null;
  return argv
    .map((arg) =>
      /^[A-Za-z0-9_./:@=+-]+$/.test(arg)
        ? arg
        : `'${arg.replace(/'/g, `'\\''`)}'`,
    )
    .join(" ");
}

export function boundedPreview(value: unknown, limit = 8192) {
  const raw = JSON.stringify(value, null, 2);
  if (raw.length <= limit) {
    return { text: raw, truncated: false, originalCharacters: raw.length };
  }
  return {
    text: `${raw.slice(0, limit)}\n…（页面仅展示前 ${limit} 字符）`,
    truncated: true,
    originalCharacters: raw.length,
  };
}
