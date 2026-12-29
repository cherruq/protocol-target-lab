export type MailProfile = "pop3" | "imap";

export type MailSpec = {
  roleId: string;
  displayName: string;
  profile: MailProfile;
  rfcLabel: string;
  scheme: string;
  tlsScheme: string;
  starttlsCommand: string;
  defaultPort: number;
  defaultTlsPort: number;
  path: string;
  overviewGuideId: string;
  verificationGuideId: string;
  caseLabels: Record<string, string>;
};

export type MailConfig = {
  bind_ip: string;
  port: number;
  tls_enabled: boolean;
  tls_port: number;
  username: string;
  password: string;
  allow_mailbox_write: boolean;
  max_connections: number;
};

const configFields = [
  "bind_ip",
  "port",
  "tls_enabled",
  "tls_port",
  "username",
  "password",
  "allow_mailbox_write",
  "max_connections",
] as const;

export function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function validUsername(value: string): boolean {
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(value);
}

export function validPassword(value: string): boolean {
  if (value.length < 1 || value.length > 64) return false;
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x21 || code > 0x7e || code === 0x3a) return false;
  }
  return true;
}

export function validPort(value: number): boolean {
  return Number.isInteger(value) && value >= 1 && value <= 65535;
}

export function isMailConfig(value: unknown): value is MailConfig {
  if (!value || typeof value !== "object") return false;
  const config = value as Record<string, unknown>;
  return (
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.tls_enabled === "boolean" &&
    typeof config.tls_port === "number" &&
    typeof config.username === "string" &&
    typeof config.password === "string" &&
    typeof config.allow_mailbox_write === "boolean" &&
    typeof config.max_connections === "number" &&
    Object.keys(config).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateMailConfig(config: MailConfig): void {
  if (!isMailConfig(config)) {
    throw new Error("邮件服务配置不完整或包含未定义的字段。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是规范的 IPv4 地址（不含多余空白或前导零）。");
  }
  const first = Number(config.bind_ip.split(".")[0]);
  if ((first >= 224 && first <= 239) || config.bind_ip === "255.255.255.255") {
    throw new Error("绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。");
  }
  if (!validPort(config.port)) {
    throw new Error("明文监听端口必须是 1～65535 之间的整数。");
  }
  if (!validPort(config.tls_port)) {
    throw new Error("TLS 监听端口必须是 1～65535 之间的整数。");
  }
  if (config.tls_enabled && config.port === config.tls_port) {
    throw new Error("启用 TLS 时，隐式 TLS 端口不能与明文监听端口相同。");
  }
  if (!validUsername(config.username)) {
    throw new Error(
      "测试用户名须以字母或数字开头，长度 1～64 字符（其余字符仅限字母、数字或 . _ -）。",
    );
  }
  if (!validPassword(config.password)) {
    throw new Error("测试口令须为 1～64 个可见 ASCII 字符，不能包含冒号 ':' 或空白字符。");
  }
  if (
    !Number.isInteger(config.max_connections) ||
    config.max_connections < 1 ||
    config.max_connections > 128
  ) {
    throw new Error("最大并发连接数必须是 1～128 之间的整数。");
  }
}

export function normalizeTlsToggle(
  config: MailConfig,
  nextEnabled: boolean,
  defaultTlsPort: number,
  savedTlsPort?: number,
): MailConfig {
  let nextTlsPort = config.tls_port;
  if (!nextEnabled && !validPort(nextTlsPort)) {
    nextTlsPort =
      savedTlsPort !== undefined && validPort(savedTlsPort)
        ? savedTlsPort
        : defaultTlsPort;
  }
  return {
    ...config,
    tls_enabled: nextEnabled,
    tls_port: nextTlsPort,
  };
}

export function sameMailConfig(a: MailConfig, b: MailConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.tls_enabled === b.tls_enabled &&
    a.tls_port === b.tls_port &&
    a.username === b.username &&
    a.password === b.password &&
    a.allow_mailbox_write === b.allow_mailbox_write &&
    a.max_connections === b.max_connections
  );
}

export function mailDescription(spec: MailSpec, config: MailConfig): string {
  const tlsPart = config.tls_enabled
    ? `${spec.starttlsCommand} + ${spec.tlsScheme.toUpperCase()} :${config.tls_port}`
    : "仅明文 TCP";
  const writePart = config.allow_mailbox_write ? "允许临时写入" : "只读邮箱";
  return `${spec.scheme}://${config.bind_ip}:${config.port} · ${tlsPart} · 用户 ${config.username} · ${writePart} · 最大并发 ${config.max_connections}`;
}
