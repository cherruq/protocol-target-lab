export type Config = {
  bind_ip: string;
  port: number;
  response_length: number;
  response_mode: "fixed" | "random";
  tls_enabled: boolean;
};

export const defaults: Config = {
  bind_ip: "0.0.0.0",
  port: 18090,
  response_length: 64,
  response_mode: "fixed",
  tls_enabled: false,
};

export const supportedMethods = [
  "GET",
  "HEAD",
  "POST",
  "PUT",
  "PATCH",
  "DELETE",
  "OPTIONS",
];

export function isHttpConfig(value: unknown): value is Config {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const config = value as Record<string, unknown>;
  return (
    Object.keys(config).length === 5 &&
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.response_length === "number" &&
    (config.response_mode === "fixed" || config.response_mode === "random") &&
    typeof config.tls_enabled === "boolean"
  );
}

export function sameGeneratedConfig(a: Config, b: Config): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.response_length === b.response_length &&
    a.response_mode === b.response_mode &&
    a.tls_enabled === b.tls_enabled
  );
}

export function validateConfig(config: Config): void {
  if (typeof config.tls_enabled !== "boolean")
    throw new Error("HTTPS 开关必须是布尔值。");
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535)
    throw new Error("端口必须是 1～65535 之间的整数。");
  if (
    !Number.isInteger(config.response_length) ||
    config.response_length < 0 ||
    config.response_length > 1048576
  )
    throw new Error("响应长度必须是 0～1048576 之间的整数字节数。");
  if (!["fixed", "random"].includes(config.response_mode))
    throw new Error("请选择固定或随机响应模式。");
}
