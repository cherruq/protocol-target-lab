import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type DnsRecord = {
  name: string;
  record_type: "A" | "AAAA";
  value: string;
  ttl: number;
};

export type DnsConfig = {
  bind_ip: string;
  port: number;
  udp_enabled: boolean;
  tcp_enabled: boolean;
  tls_enabled?: boolean;
  tls_port?: number;
  response_profile?: "standard" | "legacy-fixtures";
  fixture_set?: "final" | "short" | "wrong-id";
  records: DnsRecord[];
};

export const dnsDefaults: DnsConfig = {
  bind_ip: "0.0.0.0",
  port: 15353,
  udp_enabled: true,
  tcp_enabled: true,
  tls_enabled: false,
  tls_port: 1853,
  response_profile: "standard",
  fixture_set: "final",
  records: [
    {
      name: "device.test",
      record_type: "A",
      value: "192.0.2.28",
      ttl: 60,
    },
  ],
};

export const dnsCaseLabels: Record<string, string> = lazyGuidanceLabels(() => ({
  UDP: guideText("dns.verification.case.udp"),
  TCP: guideText("dns.verification.case.tcp"),
  TLS: guideText("dns.verification.case.tls"),
  ALL: guideText("dns.verification.case.all"),
}));

const configFields = new Set([
  "bind_ip",
  "port",
  "udp_enabled",
  "tcp_enabled",
  "tls_enabled",
  "tls_port",
  "response_profile",
  "fixture_set",
  "records",
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value && typeof value === "object" && !Array.isArray(value));
}

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function normalizeDnsName(raw: string): string {
  if (raw.endsWith("..")) {
    throw new Error(
      "记录名称须为 ASCII DNS 名称，每段 1～63 个字母、数字或连字符，首尾不能为连字符，总长不超过 253。",
    );
  }
  const name = raw.replace(/\.$/, "").toLowerCase();
  if (
    !name ||
    name.length > 253 ||
    !name
      .split(".")
      .every((label) =>
        /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(label),
      )
  ) {
    throw new Error(
      "记录名称须为 ASCII DNS 名称，每段 1～63 个字母、数字或连字符，首尾不能为连字符，总长不超过 253。",
    );
  }
  return name;
}

export function canonicalAddress(
  value: string,
  type: "A" | "AAAA",
): string {
  if (type === "A") {
    if (!validIpv4(value)) {
      throw new Error("A 记录必须填写有效 IPv4 地址。");
    }
    return value;
  }
  if (!value || value.includes("[") || value.includes("]") || /\s/.test(value)) {
    throw new Error("AAAA 记录必须填写有效 IPv6 地址。");
  }
  try {
    const parsed = new URL(`http://[${value}]/`);
    if (!parsed.hostname.startsWith("[") || !parsed.hostname.endsWith("]")) {
      throw new Error("invalid ipv6");
    }
    return parsed.hostname.slice(1, -1);
  } catch {
    throw new Error("AAAA 记录必须填写有效 IPv6 地址。");
  }
}

export function isDnsConfig(value: unknown): value is DnsConfig {
  if (!isRecord(value)) return false;
  if (!Object.keys(value).every((key) => configFields.has(key))) return false;
  if (
    typeof value.bind_ip !== "string" ||
    typeof value.port !== "number" ||
    typeof value.udp_enabled !== "boolean" ||
    typeof value.tcp_enabled !== "boolean"
  ) {
    return false;
  }
  if (value.tls_enabled !== undefined && typeof value.tls_enabled !== "boolean") {
    return false;
  }
  if (value.tls_port !== undefined && typeof value.tls_port !== "number") {
    return false;
  }
  if (
    value.response_profile !== undefined &&
    value.response_profile !== "standard" &&
    value.response_profile !== "legacy-fixtures"
  ) {
    return false;
  }
  if (
    value.fixture_set !== undefined &&
    value.fixture_set !== "final" &&
    value.fixture_set !== "short" &&
    value.fixture_set !== "wrong-id"
  ) {
    return false;
  }
  if (!Array.isArray(value.records)) return false;
  return value.records.every(
    (entry) =>
      isRecord(entry) &&
      typeof entry.name === "string" &&
      (entry.record_type === "A" || entry.record_type === "AAAA") &&
      typeof entry.value === "string" &&
      typeof entry.ttl === "number" &&
      Object.keys(entry).every((key) =>
        ["name", "record_type", "value", "ttl"].includes(key),
      ),
  );
}

export function validateDnsConfig(config: DnsConfig): void {
  if (!isDnsConfig(config)) {
    throw new Error("DNS 配置不完整或包含未定义的字段。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是有效 IPv4 地址。");
  }
  const firstOctet = Number(config.bind_ip.split(".")[0]);
  if (
    (firstOctet >= 224 && firstOctet <= 239) ||
    config.bind_ip === "255.255.255.255"
  ) {
    throw new Error("绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。");
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("DNS 端口必须是 1～65535 之间的整数。");
  }
  const tlsEnabled = Boolean(config.tls_enabled);
  const tlsPort = config.tls_port ?? 1853;
  const profile = config.response_profile ?? "standard";
  const fixtureSet = config.fixture_set ?? "final";
  if (!config.udp_enabled && !config.tcp_enabled && !tlsEnabled) {
    throw new Error("UDP、TCP 和 TLS 至少启用一种传输。");
  }
  if (!Number.isInteger(tlsPort) || tlsPort < 1 || tlsPort > 65535) {
    throw new Error("TLS 端口必须是 1～65535 之间的整数。");
  }
  if (tlsEnabled && config.tcp_enabled && tlsPort === config.port) {
    throw new Error("TCP 和 TLS 不能共用同一监听端口。");
  }
  if (
    profile === "legacy-fixtures" &&
    fixtureSet !== "final" &&
    (!config.udp_enabled || config.tcp_enabled || tlsEnabled)
  ) {
    throw new Error("short / wrong-id 场景集仅支持 UDP，请先开启 UDP 并关闭 TCP 和 TLS。");
  }
  if (config.records.length < 1 || config.records.length > 32) {
    throw new Error("请配置 1～32 条 DNS 记录。");
  }
  const sets = new Map<string, { ttl: number; count: number }>();
  const identities = new Set<string>();
  config.records.forEach((record, index) => {
    try {
      if (record.record_type !== "A" && record.record_type !== "AAAA") {
        throw new Error("记录类型仅支持 A / AAAA。");
      }
      if (!Number.isInteger(record.ttl) || record.ttl < 0 || record.ttl > 86400) {
        throw new Error("TTL 必须为 0～86400 之间的整秒数。");
      }
      const name = normalizeDnsName(record.name);
      const value = canonicalAddress(record.value, record.record_type);
      const key = `${name}/${record.record_type}`;
      const set = sets.get(key) ?? { ttl: record.ttl, count: 0 };
      if (set.ttl !== record.ttl) {
        throw new Error("同名称、同类型的一组记录必须使用相同 TTL。");
      }
      set.count += 1;
      if (set.count > 16) {
        throw new Error("同名称、同类型最多配置 16 条记录。");
      }
      sets.set(key, set);
      const identity = `${key}/${value}`;
      if (identities.has(identity)) {
        throw new Error("存在重复的名称、类型和地址记录。");
      }
      identities.add(identity);
    } catch (error) {
      throw new Error(`第 ${index + 1} 条记录：${(error as Error).message}`);
    }
  });
}

export function sameDnsConfig(a: DnsConfig, b: DnsConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.udp_enabled === b.udp_enabled &&
    a.tcp_enabled === b.tcp_enabled &&
    Boolean(a.tls_enabled) === Boolean(b.tls_enabled) &&
    (a.tls_port ?? 1853) === (b.tls_port ?? 1853) &&
    (a.response_profile ?? "standard") === (b.response_profile ?? "standard") &&
    (a.fixture_set ?? "final") === (b.fixture_set ?? "final") &&
    JSON.stringify(a.records) === JSON.stringify(b.records)
  );
}

export function dnsDescription(config: DnsConfig): string {
  const transports = [
    config.udp_enabled && "UDP",
    config.tcp_enabled && "TCP",
    config.tls_enabled && `TLS:${config.tls_port ?? 1853}`,
  ]
    .filter(Boolean)
    .join(" / ");
  const profile =
    config.response_profile === "legacy-fixtures"
      ? `固定场景（${config.fixture_set ?? "final"}）`
      : `标准模式（${config.records.length} 条静态记录）`;
  return `${config.bind_ip}:${config.port} · ${transports} · ${profile}`;
}

export function dnsConnectionCommands(config: DnsConfig): string[] {
  if (config.response_profile === "legacy-fixtures") {
    return ["plabctl invoke dns_server --input request.json"];
  }
  const first = config.records[0];
  const name = first?.name ? first.name.replace(/\.$/, "").toLowerCase() : "device.test";
  const recordType = first?.record_type ?? "A";
  const host = config.bind_ip === "0.0.0.0" ? "<target-ip>" : config.bind_ip;
  return [
    ...(config.udp_enabled
      ? [`dig @${host} -p ${config.port} ${name} ${recordType} +notcp`]
      : []),
    ...(config.tcp_enabled
      ? [`dig @${host} -p ${config.port} ${name} ${recordType} +tcp`]
      : []),
    ...(config.tls_enabled
      ? [
          `openssl s_client -connect ${host}:${config.tls_port ?? 1853} -servername protocol-target-lab.test -CAfile lab.crt -verify_return_error -verify_hostname protocol-target-lab.test`,
        ]
      : []),
    "plabctl invoke dns_server --input request.json",
  ];
}
