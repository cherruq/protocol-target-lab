export type NtpServerConfig = {
  bind_ip: string;
  port: number;
  stratum: number;
  allow_cidr: string;
  ratelimit_enabled: boolean;
  reference_id: string;
};

export type NtpServerSpec = {
  displayName: string;
  profile: "ntp" | "sntp";
  rfcLabel: string;
  scheme: string;
  defaultPort: number;
  path: string;
  overviewGuideId: string;
};

export const ntpCaseLabels: Record<string, string> = {
  ALL: "全量协议校验（ALL）",
  TIME_QUERY: "时间应答与时间戳回显（TIME_QUERY）",
  VERSION_COMPAT: "多版本兼容校验（VERSION_COMPAT）",
  PROTOCOL_EDGE: "截断报文容错与恢复（PROTOCOL_EDGE）",
};

const IPV4_RE = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;
const CIDR_RE = /^(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})\/(\d{1,2})$/;
const REFID_RE = /^[A-Z0-9]{1,4}$/;

function isValidIpv4(value: string): number[] | null {
  if (!value || value.trim() !== value) return null;
  const match = IPV4_RE.exec(value);
  if (!match) return null;
  const octets = match.slice(1).map((part) => {
    if (part.length > 1 && part.startsWith("0")) return -1;
    return Number(part);
  });
  if (octets.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) {
    return null;
  }
  return octets;
}

function isValidBindIp(value: string): boolean {
  const octets = isValidIpv4(value);
  if (!octets) return false;
  if (octets[0] >= 224 && octets[0] <= 239) return false;
  if (octets.every((n) => n === 255)) return false;
  return true;
}

export function isValidAllowCidr(value: string): boolean {
  if (!value || value.trim() !== value) return false;
  const match = CIDR_RE.exec(value);
  if (!match) return false;
  const [, ipPart, prefixPart] = match;
  if (!isValidIpv4(ipPart)) return false;
  if (prefixPart.length > 1 && prefixPart.startsWith("0")) return false;
  const prefix = Number(prefixPart);
  return Number.isInteger(prefix) && prefix >= 0 && prefix <= 32;
}

export function isNtpServerConfig(value: unknown): value is NtpServerConfig {
  if (!value || typeof value !== "object") return false;
  const cfg = value as Record<string, unknown>;
  return (
    typeof cfg.bind_ip === "string" &&
    typeof cfg.port === "number" &&
    typeof cfg.stratum === "number" &&
    typeof cfg.allow_cidr === "string" &&
    typeof cfg.ratelimit_enabled === "boolean" &&
    typeof cfg.reference_id === "string"
  );
}

export function sameNtpServerConfig(
  left: NtpServerConfig,
  right: NtpServerConfig,
): boolean {
  return (
    left.bind_ip === right.bind_ip &&
    left.port === right.port &&
    left.stratum === right.stratum &&
    left.allow_cidr === right.allow_cidr &&
    left.ratelimit_enabled === right.ratelimit_enabled &&
    left.reference_id === right.reference_id
  );
}

export function validateNtpServerConfig(config: NtpServerConfig): void {
  if (!isValidBindIp(config.bind_ip)) {
    throw new Error(
      "绑定 IPv4 地址无效：请填写有效的单播 IPv4 地址或 0.0.0.0（不能为组播或广播地址）。",
    );
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("UDP 监听端口必须为 1 到 65535 之间的整数。");
  }
  if (
    !Number.isInteger(config.stratum) ||
    config.stratum < 1 ||
    config.stratum > 15
  ) {
    throw new Error("本地层数 Stratum 必须为 1 到 15 之间的整数。");
  }
  if (!isValidAllowCidr(config.allow_cidr)) {
    throw new Error(
      "允许网段 allow_cidr 必须为有效的 IPv4 CIDR（例如 0.0.0.0/0 或 192.168.1.0/24）。",
    );
  }
  if (typeof config.ratelimit_enabled !== "boolean") {
    throw new Error("限速开关必须为布尔值。");
  }
  if (!REFID_RE.test(config.reference_id)) {
    throw new Error(
      "参考标识 reference_id 必须为 1 到 4 位大写 ASCII 字母或数字（例如 LOCL）。",
    );
  }
}

export function ntpDescription(
  spec: NtpServerSpec,
  config: NtpServerConfig,
): string {
  const rate = config.ratelimit_enabled
    ? "限速开启（interval 1 burst 8）"
    : "限速关闭";
  return `${spec.rfcLabel} · UDP ${config.bind_ip}:${config.port} · Stratum ${config.stratum} · allow ${config.allow_cidr} · ${rate} · RefID ${config.reference_id}`;
}
