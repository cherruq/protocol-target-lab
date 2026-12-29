export type DhcpConfig = {
  subnet_cidr: string;
  server_ip: string;
  pool_start: string;
  pool_end: string;
  lease_seconds: number;
  router_ip: string;
  dns_server_ip: string;
  domain_name: string;
  authoritative: boolean;
  test_peer_mac: string;
};

export const dhcpDefaults: DhcpConfig = {
  subnet_cidr: "10.240.67.0/24",
  server_ip: "10.240.67.2",
  pool_start: "10.240.67.50",
  pool_end: "10.240.67.150",
  lease_seconds: 300,
  router_ip: "10.240.67.1",
  dns_server_ip: "10.240.67.2",
  domain_name: "dhcp.protocol-target-lab.test",
  authoritative: true,
  test_peer_mac: "02:42:ac:11:67:01",
};

export const dhcpCaseLabels: Record<string, string> = {
  ALL: "完整验证套件（ALL · 3 项检查）",
  DORA_LEASE: "完整 DORA 租约与释放（DORA_LEASE）",
  RENEW_NAK: "越界请求与权威 NAK 验证（RENEW_NAK）",
  MALFORMED_RESILIENCE: "畸形报文健壮性验证（MALFORMED_RESILIENCE）",
};

const MAC_RE = /^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$/;
const DOMAIN_LABEL_RE = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

export function normalizeMac(value: string): string | null {
  if (!MAC_RE.test(value)) return null;
  const bytes = value.split(":").map((part) => Number.parseInt(part, 16));
  if ((bytes[0] & 1) !== 0 || bytes.every((b) => b === 0)) return null;
  return value.toLowerCase();
}

function parseCanonicalIpv4(value: string): number | null {
  const parts = value.split(".");
  if (parts.length !== 4) return null;
  let acc = 0;
  for (const part of parts) {
    if (!/^(0|[1-9][0-9]{0,2})$/.test(part)) return null;
    const n = Number(part);
    if (n < 0 || n > 255) return null;
    acc = (acc * 256 + n) >>> 0;
  }
  return acc;
}

export function ipv4ToString(raw: number): string {
  return [
    (raw >>> 24) & 0xff,
    (raw >>> 16) & 0xff,
    (raw >>> 8) & 0xff,
    raw & 0xff,
  ].join(".");
}

function prefixToMask(prefix: number): number {
  return prefix === 0 ? 0 : (~0 << (32 - prefix)) >>> 0;
}

function isUnicastIpv4(raw: number): boolean {
  const first = (raw >>> 24) & 0xff;
  const second = (raw >>> 16) & 0xff;
  if (raw === 0 || raw === 0xffffffff) return false;
  if (first === 127) return false;
  if (first === 169 && second === 254) return false;
  if (first >= 224) return false;
  return true;
}

export function parseSubnetCidr(value: string): {
  network: number;
  prefix: number;
  mask: number;
  broadcast: number;
  gateway: number;
} | null {
  const slash = value.indexOf("/");
  if (slash <= 0 || value.indexOf("/", slash + 1) !== -1) return null;
  const ipStr = value.slice(0, slash);
  const prefixStr = value.slice(slash + 1);
  if (!/^(2[4-8])$/.test(prefixStr)) return null;
  const raw = parseCanonicalIpv4(ipStr);
  if (raw === null) return null;
  const prefix = Number(prefixStr);
  const mask = prefixToMask(prefix);
  if ((raw & (~mask >>> 0)) !== 0) return null;

  const is10 = (raw & 0xff000000) >>> 0 === 0x0a000000;
  const is172 = (raw & 0xfff00000) >>> 0 === 0xac100000;
  const is192 = (raw & 0xffff0000) >>> 0 === 0xc0a80000;
  if (!is10 && !is172 && !is192) return null;

  const broadcast = (raw | (~mask >>> 0)) >>> 0;
  return {
    network: raw,
    prefix,
    mask,
    broadcast,
    gateway: (raw + 1) >>> 0,
  };
}

export function isDhcpConfig(value: unknown): value is DhcpConfig {
  if (!isRecord(value)) return false;
  return (
    typeof value.subnet_cidr === "string" &&
    typeof value.server_ip === "string" &&
    typeof value.pool_start === "string" &&
    typeof value.pool_end === "string" &&
    typeof value.lease_seconds === "number" &&
    Number.isInteger(value.lease_seconds) &&
    typeof value.router_ip === "string" &&
    typeof value.dns_server_ip === "string" &&
    typeof value.domain_name === "string" &&
    typeof value.authoritative === "boolean" &&
    typeof value.test_peer_mac === "string"
  );
}

export function sameDhcpConfig(a: DhcpConfig, b: DhcpConfig): boolean {
  return (
    a.subnet_cidr === b.subnet_cidr &&
    a.server_ip === b.server_ip &&
    a.pool_start === b.pool_start &&
    a.pool_end === b.pool_end &&
    a.lease_seconds === b.lease_seconds &&
    a.router_ip === b.router_ip &&
    a.dns_server_ip === b.dns_server_ip &&
    a.domain_name === b.domain_name &&
    a.authoritative === b.authoritative &&
    a.test_peer_mac.toLowerCase() === b.test_peer_mac.toLowerCase()
  );
}

export function validateDhcpConfig(config: DhcpConfig): void {
  const subnet = parseSubnetCidr(config.subnet_cidr);
  if (!subnet) {
    throw new Error(
      "子网网段（subnet_cidr）须为 RFC 1918 私有 /24～/28 标准网络地址（主机位归零，如 10.240.67.0/24）。",
    );
  }
  const server = parseCanonicalIpv4(config.server_ip);
  if (server === null || server <= subnet.network || server >= subnet.broadcast) {
    throw new Error(`服务端 IP（server_ip）须为 ${config.subnet_cidr} 内的有效主机地址。`);
  }
  if (server === subnet.gateway) {
    throw new Error(
      `服务端 IP（server_ip）不能占用隔离网桥保留网关 ${ipv4ToString(subnet.gateway)}。`,
    );
  }

  const start = parseCanonicalIpv4(config.pool_start);
  const end = parseCanonicalIpv4(config.pool_end);
  if (
    start === null ||
    end === null ||
    start <= subnet.network ||
    start >= subnet.broadcast ||
    end <= subnet.network ||
    end >= subnet.broadcast
  ) {
    throw new Error(`地址池起止（pool_start / pool_end）须位于 ${config.subnet_cidr} 内。`);
  }
  if (start > end) {
    throw new Error("地址池起始地址（pool_start）不能大于结束地址（pool_end）。");
  }
  if (start <= subnet.gateway && subnet.gateway <= end) {
    throw new Error(
      `地址池区间必须排除隔离网桥保留网关 ${ipv4ToString(subnet.gateway)}。`,
    );
  }
  if (start <= server && server <= end) {
    throw new Error(`地址池区间必须排除服务端 IP ${config.server_ip}。`);
  }
  const poolSize = end - start + 1;
  if (poolSize > 200) {
    throw new Error(`地址池容量不能超过 200 个地址（当前 ${poolSize}）。`);
  }

  if (
    !Number.isInteger(config.lease_seconds) ||
    config.lease_seconds < 120 ||
    config.lease_seconds > 86400
  ) {
    throw new Error("租约时长（lease_seconds）须为 120～86400 秒的整数（dnsmasq 最小租期 120 秒）。");
  }

  if (config.router_ip !== "") {
    const router = parseCanonicalIpv4(config.router_ip);
    if (router === null || !isUnicastIpv4(router)) {
      throw new Error("默认网关（router_ip）须留空或填写有效单播 IPv4 地址。");
    }
  }
  if (config.dns_server_ip !== "") {
    const dns = parseCanonicalIpv4(config.dns_server_ip);
    if (dns === null || !isUnicastIpv4(dns)) {
      throw new Error("DNS 服务器（dns_server_ip）须留空或填写有效单播 IPv4 地址。");
    }
  }

  if (config.domain_name !== "") {
    if (
      config.domain_name.length > 128 ||
      config.domain_name.trim() !== config.domain_name ||
      config.domain_name.split(".").some((label) => !DOMAIN_LABEL_RE.test(label))
    ) {
      throw new Error("域名（domain_name）须留空或为 1～128 字节合法 ASCII DNS 域名。");
    }
  }

  if (!normalizeMac(config.test_peer_mac)) {
    throw new Error("验证对端 MAC（test_peer_mac）须为非零单播 MAC 地址。");
  }
}

export function dhcpDescription(config: DhcpConfig): string {
  const auth = config.authoritative ? "权威模式（Authoritative）" : "非权威模式";
  return `${config.subnet_cidr} · 服务端 ${config.server_ip} · 池 ${config.pool_start}–${config.pool_end} · 租期 ${config.lease_seconds}s · ${auth}`;
}

export function quoteShellCommand(argv: string[]): string {
  return argv
    .map((arg) =>
      /^[A-Za-z0-9_./:@=+-]+$/.test(arg)
        ? arg
        : `'${arg.replaceAll("'", "'\\''")}'`,
    )
    .join(" ");
}

export function boundedPreview(
  value: unknown,
  limit = 6000,
): { text: string; truncated: boolean; originalCharacters: number } {
  const text = JSON.stringify(value, null, 2);
  if (text.length <= limit) {
    return { text, truncated: false, originalCharacters: text.length };
  }
  return {
    text: `${text.slice(0, limit)}\n…（已截断）`,
    truncated: true,
    originalCharacters: text.length,
  };
}
