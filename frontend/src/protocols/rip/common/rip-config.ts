export type RipSpec = {
  roleId: string;
  displayName: string;
  ripVersion: 1 | 2;
  supportsAuth: boolean;
  rfcLabel: string;
  modeLabel: string;
  observerPort: number;
  path: string;
  configGuideId: string;
  verificationGuideId: string;
};

export type RipConfig = {
  subnet_cidr: string;
  router_ip: string;
  peer_ip: string;
  router_id: string;
  update_time: number;
  timeout_time: number;
  advertised_routes: string[];
  auth_mode?: "none" | "plaintext";
  auth_password?: string;
};

export type ParsedSubnet = {
  network: number;
  broadcast: number;
  mask: number;
  prefix: number;
  gateway: number;
};

export const ripCaseLabels: Record<string, string> = {
  ALL: "完整验证套件（ALL）",
  REQUEST_TABLE: "路由表请求与通告核验（REQUEST_TABLE）",
  ROUTE_LEARN_WITHDRAW: "动态学习与 metric 16 撤销（ROUTE_LEARN_WITHDRAW）",
  VERSION_AND_MALFORMED: "版本隔离与畸形报文容错（VERSION_AND_MALFORMED）",
  AUTH_REJECT: "错误口令拒绝验证（AUTH_REJECT）",
};

const MAX_PREVIEW_CHARS = 4096;
const AUTH_PASSWORD_RE = /^[!-~]{1,16}$/;
export const DEFAULT_RIP_AUTH_PASSWORD = "labripv2";

export function validRipAuthPassword(pwd: string): boolean {
  return (
    AUTH_PASSWORD_RE.test(pwd) &&
    !pwd.includes('"') &&
    !pwd.includes("\\") &&
    !pwd.includes(";")
  );
}

export function normalizeAuthModeChange(
  config: RipConfig,
  nextMode: "none" | "plaintext",
  savedPassword?: string,
): RipConfig {
  if (nextMode === "none" && !validRipAuthPassword(config.auth_password ?? "")) {
    const fallback =
      savedPassword && validRipAuthPassword(savedPassword)
        ? savedPassword
        : DEFAULT_RIP_AUTH_PASSWORD;
    return { ...config, auth_mode: nextMode, auth_password: fallback };
  }
  return { ...config, auth_mode: nextMode };
}

export function parseIpv4(raw: string): number | null {
  if (raw !== raw.trim() || !raw) return null;
  const parts = raw.split(".");
  if (parts.length !== 4) return null;
  let value = 0;
  for (const part of parts) {
    if (!/^(0|[1-9]\d{0,2})$/.test(part)) return null;
    const n = Number(part);
    if (n < 0 || n > 255) return null;
    value = ((value << 8) | n) >>> 0;
  }
  return value;
}

export function ipv4ToString(value: number): string {
  return [
    (value >>> 24) & 0xff,
    (value >>> 16) & 0xff,
    (value >>> 8) & 0xff,
    value & 0xff,
  ].join(".");
}

export function parseCidrStrict(raw: string): { network: number; prefix: number } | null {
  if (raw !== raw.trim() || !raw.includes("/")) return null;
  const parts = raw.split("/");
  if (parts.length !== 2) return null;
  const ip = parseIpv4(parts[0]);
  if (ip === null || !/^[1-9]\d?$/.test(parts[1])) return null;
  const prefix = Number(parts[1]);
  if (prefix < 1 || prefix > 32) return null;
  const mask = (0xffffffff << (32 - prefix)) >>> 0;
  if (((ip & mask) >>> 0) !== ip) return null;
  return { network: ip, prefix };
}

export function cidrsOverlap(
  netA: number,
  prefixA: number,
  netB: number,
  prefixB: number,
): boolean {
  const minPrefix = Math.min(prefixA, prefixB);
  const mask = minPrefix === 0 ? 0 : (0xffffffff << (32 - minPrefix)) >>> 0;
  return ((netA & mask) >>> 0) === ((netB & mask) >>> 0);
}

export function parseSubnetCidr(raw: string): ParsedSubnet | null {
  const parsed = parseCidrStrict(raw);
  if (!parsed || parsed.prefix < 24 || parsed.prefix > 28) return null;
  const { network, prefix } = parsed;
  const mask = (0xffffffff << (32 - prefix)) >>> 0;
  const o0 = (network >>> 24) & 0xff;
  const o1 = (network >>> 16) & 0xff;
  const isRfc1918 =
    o0 === 10 || (o0 === 172 && o1 >= 16 && o1 <= 31) || (o0 === 192 && o1 === 168);
  if (!isRfc1918) return null;
  const broadcast = (network | (~mask >>> 0)) >>> 0;
  return { network, broadcast, mask, prefix, gateway: (network + 1) >>> 0 };
}

function classfulPrefixLen(ip: number): number | null {
  const first = (ip >>> 24) & 0xff;
  if (first >= 1 && first <= 126) return 8;
  if (first >= 128 && first <= 191) return 16;
  if (first >= 192 && first <= 223) return 24;
  return null;
}

function isRoutableUnicastNet(net: number, prefix: number): boolean {
  const first = (net >>> 24) & 0xff;
  if (first === 0 || first === 127 || first >= 224) return false;
  const linkLocal = ((169 << 24) | (254 << 16)) >>> 0;
  return !cidrsOverlap(net, prefix, linkLocal, 16);
}

export function isRipConfig(spec: RipSpec, value: unknown): value is RipConfig {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const c = value as Record<string, unknown>;
  const commonOk =
    typeof c.subnet_cidr === "string" &&
    typeof c.router_ip === "string" &&
    typeof c.peer_ip === "string" &&
    typeof c.router_id === "string" &&
    typeof c.update_time === "number" &&
    typeof c.timeout_time === "number" &&
    Array.isArray(c.advertised_routes) &&
    c.advertised_routes.every((item) => typeof item === "string");
  if (!commonOk) return false;
  if (spec.supportsAuth) {
    return (
      (c.auth_mode === "none" || c.auth_mode === "plaintext") &&
      typeof c.auth_password === "string"
    );
  }
  return !("auth_mode" in c) && !("auth_password" in c);
}

export function sameRipConfig(spec: RipSpec, a: RipConfig, b: RipConfig): boolean {
  const routesEqual =
    a.advertised_routes.length === b.advertised_routes.length &&
    a.advertised_routes.every((r, idx) => r === b.advertised_routes[idx]);
  const commonEqual =
    a.subnet_cidr === b.subnet_cidr &&
    a.router_ip === b.router_ip &&
    a.peer_ip === b.peer_ip &&
    a.router_id === b.router_id &&
    a.update_time === b.update_time &&
    a.timeout_time === b.timeout_time &&
    routesEqual;
  if (!commonEqual) return false;
  if (spec.supportsAuth) {
    return a.auth_mode === b.auth_mode && a.auth_password === b.auth_password;
  }
  return true;
}

export function validateRipConfig(spec: RipSpec, config: RipConfig): void {
  const subnet = parseSubnetCidr(config.subnet_cidr);
  if (!subnet) {
    throw new Error(
      "隔离网段须为 RFC 1918 私有 /24～/28 网络地址（主机位为 0，不含前导零或正号）。",
    );
  }
  const routerIp = parseIpv4(config.router_ip);
  if (
    routerIp === null ||
    ((routerIp & subnet.mask) >>> 0) !== subnet.network ||
    routerIp === subnet.network ||
    routerIp === subnet.broadcast
  ) {
    throw new Error(`router_ip 须为 ${config.subnet_cidr} 内的有效主机地址。`);
  }
  if (routerIp === subnet.gateway) {
    throw new Error(
      `router_ip 不能与网桥保留网关 ${ipv4ToString(subnet.gateway)} 相同。`,
    );
  }
  const peerIp = parseIpv4(config.peer_ip);
  if (
    peerIp === null ||
    ((peerIp & subnet.mask) >>> 0) !== subnet.network ||
    peerIp === subnet.network ||
    peerIp === subnet.broadcast
  ) {
    throw new Error(`peer_ip 须为 ${config.subnet_cidr} 内的有效主机地址。`);
  }
  if (peerIp === subnet.gateway) {
    throw new Error(
      `peer_ip 不能与网桥保留网关 ${ipv4ToString(subnet.gateway)} 相同。`,
    );
  }
  if (peerIp === routerIp) {
    throw new Error("peer_ip 必须与 router_ip 不同。");
  }

  const routerId = parseIpv4(config.router_id);
  const firstId = routerId === null ? 0 : (routerId >>> 24) & 0xff;
  if (
    routerId === null ||
    routerId === 0 ||
    routerId === 0xffffffff ||
    firstId === 127 ||
    firstId >= 224
  ) {
    throw new Error("router_id 须为非零单播 IPv4 路由器标识。");
  }

  if (
    !Number.isInteger(config.update_time) ||
    config.update_time < 2 ||
    config.update_time > 60
  ) {
    throw new Error("update_time 须为 2～60 秒之间的整数。");
  }
  if (
    !Number.isInteger(config.timeout_time) ||
    config.timeout_time < 10 ||
    config.timeout_time > 300
  ) {
    throw new Error("timeout_time 须为 10～300 秒之间的整数。");
  }
  if (config.timeout_time < config.update_time * 3) {
    throw new Error("timeout_time 不能小于 update_time 的 3 倍。");
  }

  if (
    !Array.isArray(config.advertised_routes) ||
    config.advertised_routes.length < 1 ||
    config.advertised_routes.length > 8
  ) {
    throw new Error("advertised_routes 须包含 1～8 条有效 IPv4 路由前缀。");
  }
  const seen = new Set<string>();
  for (let i = 0; i < config.advertised_routes.length; i += 1) {
    const raw = config.advertised_routes[i];
    const parsed = parseCidrStrict(raw);
    if (!parsed) {
      throw new Error(
        `第 ${i + 1} 条通告路由“${raw}”不是严格 IPv4 CIDR（主机位须为 0，前缀长度不含前导零或正号）。`,
      );
    }
    if (!isRoutableUnicastNet(parsed.network, parsed.prefix)) {
      throw new Error(
        `第 ${i + 1} 条通告路由“${raw}”须为可路由单播 IPv4 网段。`,
      );
    }
    if (
      cidrsOverlap(parsed.network, parsed.prefix, subnet.network, subnet.prefix)
    ) {
      throw new Error(
        `第 ${i + 1} 条通告路由“${raw}”不得与隔离数据网段 ${config.subnet_cidr} 重叠。`,
      );
    }
    if (spec.ripVersion === 1) {
      const expected = classfulPrefixLen(parsed.network);
      if (expected === null || parsed.prefix !== expected) {
        throw new Error(
          `第 ${i + 1} 条通告路由“${raw}”不符合 RIPv1 有类掩码要求（A 类 /8、B 类 /16、C 类 /24）。`,
        );
      }
    } else if (parsed.prefix < 8 || parsed.prefix > 30) {
      throw new Error(
        `第 ${i + 1} 条通告路由“${raw}”的前缀长度须在 /8～/30 范围内。`,
      );
    }
    const canonical = `${ipv4ToString(parsed.network)}/${parsed.prefix}`;
    if (seen.has(canonical)) {
      throw new Error(`通告路由包含重复前缀 ${canonical}。`);
    }
    seen.add(canonical);
  }

  if (spec.supportsAuth) {
    if (config.auth_mode !== "none" && config.auth_mode !== "plaintext") {
      throw new Error("auth_mode 须为 none 或 plaintext。");
    }
    if (!validRipAuthPassword(config.auth_password ?? "")) {
      throw new Error(
        "auth_password 须为 1～16 位可见 ASCII 字符，且不含空白、双引号、反斜杠或分号。",
      );
    }
  }
}

export function ripDescription(spec: RipSpec, config: RipConfig): string {
  const parts = [
    `网段 ${config.subnet_cidr}`,
    `router_ip ${config.router_ip}`,
    `peer_ip ${config.peer_ip}`,
    `router_id ${config.router_id}`,
    `更新 ${config.update_time}s / 超时 ${config.timeout_time}s`,
    `通告 ${config.advertised_routes.length} 条路由（${config.advertised_routes.join(", ")}）`,
  ];
  if (spec.supportsAuth) {
    parts.push(
      config.auth_mode === "plaintext"
        ? "认证：plaintext（口令已隐藏）"
        : "认证：关闭（none）",
    );
  }
  return parts.join(" · ");
}

export function redactRipConfigForExport(config: RipConfig): RipConfig {
  if (!("auth_password" in config)) return config;
  return { ...config, auth_password: "[REDACTED]" };
}

export function boundedPreview(value: unknown): {
  text: string;
  truncated: boolean;
  originalCharacters: number;
} {
  const full = JSON.stringify(value, null, 2) ?? "";
  if (full.length <= MAX_PREVIEW_CHARS) {
    return { text: full, truncated: false, originalCharacters: full.length };
  }
  return {
    text: `${full.slice(0, MAX_PREVIEW_CHARS)}\n…（已截断）`,
    truncated: true,
    originalCharacters: full.length,
  };
}

export function quoteShellCommand(argv: string[]): string {
  return argv
    .map((token) =>
      /^[A-Za-z0-9_./:=,@+-]+$/.test(token)
        ? token
        : `'${token.replace(/'/g, `'\\''`)}'`,
    )
    .join(" ");
}
