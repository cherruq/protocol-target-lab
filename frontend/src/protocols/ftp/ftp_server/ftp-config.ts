import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type FtpConfig = {
  bind_ip: string;
  port: number;
  passive_port_start: number;
  passive_port_end: number;
  masquerade_address: string;
  banner: string;
  anonymous_enabled: boolean;
  allow_write: boolean;
  username: string;
  password: string;
  max_file_bytes: number;
  max_connections: number;
};

export const ftpDefaults: FtpConfig = {
  bind_ip: "0.0.0.0",
  port: 21,
  passive_port_start: 21100,
  passive_port_end: 21119,
  masquerade_address: "",
  banner: "Protocol Target Lab FTP ready.",
  anonymous_enabled: true,
  allow_write: false,
  username: "labftp",
  password: "labpass",
  max_file_bytes: 65536,
  max_connections: 32,
};

export const ftpCaseLabels: Record<string, string> = lazyGuidanceLabels(() => ({
  BANNER_LOGIN: guideText("ftp.verification.case.banner_login"),
  LIST_RETR: guideText("ftp.verification.case.list_retr"),
  PASV_DATA: guideText("ftp.verification.case.pasv_data"),
  AUTH_REJECT: guideText("ftp.verification.case.auth_reject"),
  WRITE_ROUNDTRIP: guideText("ftp.verification.case.write_roundtrip"),
  ALL: guideText("ftp.verification.case.all"),
}));

const configFields = [
  "bind_ip",
  "port",
  "passive_port_start",
  "passive_port_end",
  "masquerade_address",
  "banner",
  "anonymous_enabled",
  "allow_write",
  "username",
  "password",
  "max_file_bytes",
  "max_connections",
] as const;

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function validBanner(value: string): boolean {
  if (value.length < 1 || value.length > 128 || value.trim().length === 0) {
    return false;
  }
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || code > 0x7e) return false;
  }
  return true;
}

export function validCredential(value: string): boolean {
  if (value.length < 1 || value.length > 64) return false;
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x21 || code > 0x7e) return false;
  }
  return true;
}

export function validMaxFileBytes(value: number): boolean {
  return Number.isInteger(value) && value >= 1024 && value <= 1048576;
}

export function isFtpConfig(value: unknown): value is FtpConfig {
  if (!value || typeof value !== "object") return false;
  const config = value as Record<string, unknown>;
  return (
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.passive_port_start === "number" &&
    typeof config.passive_port_end === "number" &&
    typeof config.masquerade_address === "string" &&
    typeof config.banner === "string" &&
    typeof config.anonymous_enabled === "boolean" &&
    typeof config.allow_write === "boolean" &&
    typeof config.username === "string" &&
    typeof config.password === "string" &&
    typeof config.max_file_bytes === "number" &&
    typeof config.max_connections === "number" &&
    Object.keys(config).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateFtpConfig(config: FtpConfig): void {
  if (!isFtpConfig(config)) {
    throw new Error("FTP 配置不完整或包含未定义的字段。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是有效 IPv4 地址。");
  }
  const first = Number(config.bind_ip.split(".")[0]);
  if ((first >= 224 && first <= 239) || config.bind_ip === "255.255.255.255") {
    throw new Error("绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。");
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("FTP 控制端口必须是 1～65535 之间的整数。");
  }
  if (
    !Number.isInteger(config.passive_port_start) ||
    config.passive_port_start < 1024 ||
    config.passive_port_start > 65535
  ) {
    throw new Error("被动端口起始值必须是 1024～65535 之间的整数。");
  }
  if (
    !Number.isInteger(config.passive_port_end) ||
    config.passive_port_end < 1024 ||
    config.passive_port_end > 65535
  ) {
    throw new Error("被动端口结束值必须是 1024～65535 之间的整数。");
  }
  if (config.passive_port_start > config.passive_port_end) {
    throw new Error("被动端口起始值不能大于结束值。");
  }
  if (config.passive_port_end - config.passive_port_start + 1 > 64) {
    throw new Error("被动端口区间跨度最多为 64 个端口。");
  }
  if (
    config.port >= config.passive_port_start &&
    config.port <= config.passive_port_end
  ) {
    throw new Error("FTP 控制端口不能与被动数据端口区间重叠。");
  }
  if (config.masquerade_address !== "") {
    if (!validIpv4(config.masquerade_address)) {
      throw new Error("NAT 伪装地址必须留空或填写有效单播 IPv4 地址。");
    }
    const masqFirst = Number(config.masquerade_address.split(".")[0]);
    if (
      config.masquerade_address === "0.0.0.0" ||
      (masqFirst >= 224 && masqFirst <= 239) ||
      config.masquerade_address === "255.255.255.255"
    ) {
      throw new Error(
        "NAT 伪装地址不能为 0.0.0.0、组播地址或广播地址。",
      );
    }
  }
  if (!validBanner(config.banner)) {
    throw new Error("欢迎横幅须为 1～128 个不含换行控制字符的可见 ASCII 字符。");
  }
  if (!validCredential(config.username)) {
    throw new Error("认证用户名须为 1～64 个不含空白或控制字符的可见 ASCII 字符。");
  }
  if (config.username.toLowerCase() === "anonymous") {
    throw new Error("认证用户名不能为保留名 anonymous（匿名访问请使用匿名开关）。");
  }
  if (!validCredential(config.password)) {
    throw new Error("认证口令须为 1～64 个不含空白或控制字符的可见 ASCII 字符。");
  }
  if (!validMaxFileBytes(config.max_file_bytes)) {
    throw new Error("单文件上传上限必须是 1024～1048576 字节之间的整数。");
  }
  if (
    !Number.isInteger(config.max_connections) ||
    config.max_connections < 1 ||
    config.max_connections > 128
  ) {
    throw new Error("最大并发连接数必须是 1～128 之间的整数。");
  }
}

export function sameFtpConfig(a: FtpConfig, b: FtpConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.passive_port_start === b.passive_port_start &&
    a.passive_port_end === b.passive_port_end &&
    a.masquerade_address === b.masquerade_address &&
    a.banner === b.banner &&
    a.anonymous_enabled === b.anonymous_enabled &&
    a.allow_write === b.allow_write &&
    a.username === b.username &&
    a.password === b.password &&
    a.max_file_bytes === b.max_file_bytes &&
    a.max_connections === b.max_connections
  );
}

export function ftpDescription(config: FtpConfig): string {
  const anonPart = config.anonymous_enabled ? "匿名只读开启" : "匿名关闭";
  const writePart = config.allow_write
    ? `隔离写入开启（单文件上限 ${config.max_file_bytes} B）`
    : "只读模式";
  const masqPart = config.masquerade_address
    ? ` · NAT 伪装 ${config.masquerade_address}`
    : "";
  return `ftp://${config.bind_ip}:${config.port} · PASV ${config.passive_port_start}-${config.passive_port_end}${masqPart} · 用户 ${config.username} · ${anonPart} · ${writePart} · 最大并发 ${config.max_connections}`;
}
