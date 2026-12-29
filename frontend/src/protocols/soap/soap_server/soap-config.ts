import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type SoapVersion = "1.1" | "1.2" | "both";
export type SoapResponseMode =
  | "normal"
  | "soap_fault"
  | "http_error"
  | "malformed_xml";

export type SoapConfig = {
  bind_ip: string;
  port: number;
  tls_enabled: boolean;
  tls_port: number;
  service_path: string;
  soap_version: SoapVersion;
  response_mode: SoapResponseMode;
  max_connections: number;
  max_body_bytes: number;
};

export const soapDefaults: SoapConfig = {
  bind_ip: "0.0.0.0",
  port: 8080,
  tls_enabled: false,
  tls_port: 8443,
  service_path: "/soap",
  soap_version: "both",
  response_mode: "normal",
  max_connections: 32,
  max_body_bytes: 65536,
};

export const soapCaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    WSDL: guideText("soap.verification.case.wsdl"),
    SOAP11: guideText("soap.verification.case.soap11"),
    SOAP12: guideText("soap.verification.case.soap12"),
    FAULT: guideText("soap.verification.case.fault"),
    TLS: guideText("soap.verification.case.tls"),
    ALL: guideText("soap.verification.case.all"),
  }),
);

export const soapVersionLabels: Record<SoapVersion, string> = {
  both: "SOAP 1.1 + 1.2（同时兼容）",
  "1.1": "仅 SOAP 1.1（text/xml）",
  "1.2": "仅 SOAP 1.2（application/soap+xml）",
};

export const soapResponseModeLabels: Record<SoapResponseMode, string> = {
  normal: "normal（正常响应 Ping/Echo/Add）",
  soap_fault: "soap_fault（始终返回 SOAP Fault）",
  http_error: "http_error（始终返回 HTTP 503）",
  malformed_xml: "malformed_xml（返回截断畸形 XML）",
};

const configFields = [
  "bind_ip",
  "port",
  "tls_enabled",
  "tls_port",
  "service_path",
  "soap_version",
  "response_mode",
  "max_connections",
  "max_body_bytes",
] as const;

const validVersions: readonly string[] = ["1.1", "1.2", "both"];
const validModes: readonly string[] = [
  "normal",
  "soap_fault",
  "http_error",
  "malformed_xml",
];

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function validServicePath(path: string): boolean {
  if (!path.startsWith("/") || path.length === 0 || path.length > 128) {
    return false;
  }
  if (path === "/") return true;
  if (path.endsWith("/")) return false;
  return path
    .slice(1)
    .split("/")
    .every(
      (segment) =>
        segment.length > 0 &&
        segment !== "." &&
        segment !== ".." &&
        /^[A-Za-z0-9._-]+$/.test(segment),
    );
}

export function isSoapConfig(value: unknown): value is SoapConfig {
  if (!value || typeof value !== "object") return false;
  const config = value as Record<string, unknown>;
  return (
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.tls_enabled === "boolean" &&
    typeof config.tls_port === "number" &&
    typeof config.service_path === "string" &&
    typeof config.soap_version === "string" &&
    validVersions.includes(config.soap_version) &&
    typeof config.response_mode === "string" &&
    validModes.includes(config.response_mode) &&
    typeof config.max_connections === "number" &&
    typeof config.max_body_bytes === "number" &&
    Object.keys(config).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateSoapConfig(config: SoapConfig): void {
  if (!isSoapConfig(config)) {
    throw new Error("SOAP 配置不完整或包含未定义的字段。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是有效 IPv4 地址。");
  }
  const first = Number(config.bind_ip.split(".")[0]);
  if ((first >= 224 && first <= 239) || config.bind_ip === "255.255.255.255") {
    throw new Error("绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。");
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("HTTP 端口必须是 1～65535 之间的整数。");
  }
  if (
    !Number.isInteger(config.tls_port) ||
    config.tls_port < 1 ||
    config.tls_port > 65535
  ) {
    throw new Error("HTTPS 端口必须是 1～65535 之间的整数。");
  }
  if (config.tls_enabled && config.tls_port === config.port) {
    throw new Error("启用 HTTPS 时，TLS 端口必须与 HTTP 端口不同。");
  }
  if (!validServicePath(config.service_path)) {
    throw new Error(
      "服务路径必须以 / 开头（1～128 字符），仅允许安全 ASCII 路径段且不能以 / 结尾（根路径 / 除外）。",
    );
  }
  if (
    !Number.isInteger(config.max_connections) ||
    config.max_connections < 1 ||
    config.max_connections > 128
  ) {
    throw new Error("最大并发连接数必须是 1～128 之间的整数。");
  }
  if (
    !Number.isInteger(config.max_body_bytes) ||
    config.max_body_bytes < 1024 ||
    config.max_body_bytes > 1048576
  ) {
    throw new Error("单次请求体上限必须是 1024～1048576 字节之间的整数。");
  }
}

export function sameSoapConfig(a: SoapConfig, b: SoapConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.tls_enabled === b.tls_enabled &&
    a.tls_port === b.tls_port &&
    a.service_path === b.service_path &&
    a.soap_version === b.soap_version &&
    a.response_mode === b.response_mode &&
    a.max_connections === b.max_connections &&
    a.max_body_bytes === b.max_body_bytes
  );
}

export function soapDescription(config: SoapConfig): string {
  const tlsPart = config.tls_enabled
    ? `HTTPS ${config.bind_ip}:${config.tls_port}`
    : "未启用 HTTPS";
  return `HTTP ${config.bind_ip}:${config.port}${config.service_path} · ${tlsPart} · 版本 ${config.soap_version} · 模式 ${config.response_mode} · 最大并发 ${config.max_connections} · 报文上限 ${config.max_body_bytes} B`;
}
