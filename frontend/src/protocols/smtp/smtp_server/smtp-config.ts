import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type SmtpAuthMode = "none" | "optional" | "required";
export type SmtpResponseMode = "accept" | "reject_rcpt" | "tempfail_data";

export type SmtpConfig = {
  bind_ip: string;
  port: number;
  hostname: string;
  starttls_enabled: boolean;
  auth_mode: SmtpAuthMode;
  username: string;
  password: string;
  max_message_bytes: number;
  max_connections: number;
  response_mode: SmtpResponseMode;
};

export const smtpDefaults: SmtpConfig = {
  bind_ip: "0.0.0.0",
  port: 25,
  hostname: "mail.protocol-target-lab.test",
  starttls_enabled: true,
  auth_mode: "none",
  username: "labuser",
  password: "labpass",
  max_message_bytes: 65536,
  max_connections: 32,
  response_mode: "accept",
};

export const smtpCaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    EHLO: guideText("smtp.verification.case.ehlo"),
    MAIL_FLOW: guideText("smtp.verification.case.mail_flow"),
    STARTTLS: guideText("smtp.verification.case.starttls"),
    AUTH: guideText("smtp.verification.case.auth"),
    LIMITS: guideText("smtp.verification.case.limits"),
    ALL: guideText("smtp.verification.case.all"),
  }),
);

export const smtpAuthModeLabels: Record<SmtpAuthMode, string> = {
  none: "none（关闭 AUTH，仅允许匿名会话）",
  optional: "optional（通告 AUTH PLAIN/LOGIN，匿名与认证均可）",
  required: "required（强制 AUTH PLAIN/LOGIN 后方可 MAIL FROM）",
};

export const smtpResponseModeLabels: Record<SmtpResponseMode, string> = {
  accept: "accept（正常接收并返回 250 OK）",
  reject_rcpt: "reject_rcpt（RCPT TO 返回 550 Mailbox unavailable）",
  tempfail_data: "tempfail_data（DATA 返回 451 临时故障）",
};

const configFields = [
  "bind_ip",
  "port",
  "hostname",
  "starttls_enabled",
  "auth_mode",
  "username",
  "password",
  "max_message_bytes",
  "max_connections",
  "response_mode",
] as const;

const validAuthModes: readonly string[] = ["none", "optional", "required"];
const validResponseModes: readonly string[] = [
  "accept",
  "reject_rcpt",
  "tempfail_data",
];

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function validHostname(value: string): boolean {
  if (value.length < 1 || value.length > 253) return false;
  return /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$/.test(
    value,
  );
}

export function validCredential(value: string): boolean {
  if (value.length < 1 || value.length > 64) return false;
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x21 || code > 0x7e) return false;
  }
  return true;
}

export function isSmtpConfig(value: unknown): value is SmtpConfig {
  if (!value || typeof value !== "object") return false;
  const config = value as Record<string, unknown>;
  return (
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.hostname === "string" &&
    typeof config.starttls_enabled === "boolean" &&
    typeof config.auth_mode === "string" &&
    validAuthModes.includes(config.auth_mode) &&
    typeof config.username === "string" &&
    typeof config.password === "string" &&
    typeof config.max_message_bytes === "number" &&
    typeof config.max_connections === "number" &&
    typeof config.response_mode === "string" &&
    validResponseModes.includes(config.response_mode) &&
    Object.keys(config).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateSmtpConfig(config: SmtpConfig): void {
  if (!isSmtpConfig(config)) {
    throw new Error("SMTP 配置不完整或包含未定义的字段。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是有效 IPv4 地址。");
  }
  const first = Number(config.bind_ip.split(".")[0]);
  if ((first >= 224 && first <= 239) || config.bind_ip === "255.255.255.255") {
    throw new Error("绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。");
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("SMTP 端口必须是 1～65535 之间的整数。");
  }
  if (!validHostname(config.hostname)) {
    throw new Error(
      "主机名必须是合法的 ASCII DNS 主机名（1～253 字符，标签仅含字母/数字/连字符且不以连字符起止）。",
    );
  }
  if (!validCredential(config.username)) {
    throw new Error("测试用户名须为 1～64 个不含空白或控制字符的可见 ASCII 字符。");
  }
  if (!validCredential(config.password)) {
    throw new Error("测试口令须为 1～64 个不含空白或控制字符的可见 ASCII 字符。");
  }
  if (
    !Number.isInteger(config.max_message_bytes) ||
    config.max_message_bytes < 1024 ||
    config.max_message_bytes > 1048576
  ) {
    throw new Error("单封邮件上限必须是 1024～1048576 字节之间的整数。");
  }
  if (
    !Number.isInteger(config.max_connections) ||
    config.max_connections < 1 ||
    config.max_connections > 128
  ) {
    throw new Error("最大并发连接数必须是 1～128 之间的整数。");
  }
}

export function sameSmtpConfig(a: SmtpConfig, b: SmtpConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.hostname === b.hostname &&
    a.starttls_enabled === b.starttls_enabled &&
    a.auth_mode === b.auth_mode &&
    a.username === b.username &&
    a.password === b.password &&
    a.max_message_bytes === b.max_message_bytes &&
    a.max_connections === b.max_connections &&
    a.response_mode === b.response_mode
  );
}

export function smtpDescription(config: SmtpConfig): string {
  const tlsPart = config.starttls_enabled ? "STARTTLS 开启" : "纯明文 TCP";
  const authPart =
    config.auth_mode === "none"
      ? "AUTH 关闭"
      : `AUTH ${config.auth_mode}（用户 ${config.username}）`;
  return `smtp://${config.bind_ip}:${config.port} · 主机名 ${config.hostname} · ${tlsPart} · ${authPart} · 模式 ${config.response_mode} · 最大并发 ${config.max_connections} · 邮件上限 ${config.max_message_bytes} B`;
}
