import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type RtpConfig = {
  bind_ip: string;
  port: number;
  max_packet_size: number;
};

export const rtpDefaults: RtpConfig = {
  bind_ip: "0.0.0.0",
  port: 5004,
  max_packet_size: 2048,
};

export const rtpCaseLabels: Record<string, string> = lazyGuidanceLabels(() => ({
  BASIC: guideText("rtp.verification.case.basic"),
  CSRC_EXTENSION: guideText("rtp.verification.case.csrc_extension"),
  PADDING: guideText("rtp.verification.case.padding"),
  SEQUENCE: guideText("rtp.verification.case.sequence"),
  ALL: guideText("rtp.verification.case.all"),
}));

const configFields = ["bind_ip", "port", "max_packet_size"] as const;

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function isRtpConfig(value: unknown): value is RtpConfig {
  if (!value || typeof value !== "object") return false;
  const config = value as Record<string, unknown>;
  return (
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.max_packet_size === "number" &&
    Object.keys(config).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateRtpConfig(config: RtpConfig): void {
  if (!isRtpConfig(config)) {
    throw new Error("RTP 配置必须包含完整、无多余字段的 bind_ip、port 和 max_packet_size。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是有效 IPv4 地址。");
  }
  const first = Number(config.bind_ip.split(".")[0]);
  if ((first >= 224 && first <= 239) || config.bind_ip === "255.255.255.255") {
    throw new Error("绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。");
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("UDP 端口必须是 1～65535 之间的整数。");
  }
  if (
    !Number.isInteger(config.max_packet_size) ||
    config.max_packet_size < 64 ||
    config.max_packet_size > 65507
  ) {
    throw new Error(
      "最大 UDP 报文大小必须是 64～65507 之间的整数（限制完整 UDP 载荷字节数）。",
    );
  }
}

export function sameRtpConfig(a: RtpConfig, b: RtpConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.max_packet_size === b.max_packet_size
  );
}

export function rtpDescription(config: RtpConfig): string {
  return `UDP ${config.bind_ip}:${config.port} · 最大报文 ${config.max_packet_size.toLocaleString()} 字节 · 私有回环观察器 127.0.0.1:18081（无 RTP ACK）`;
}
