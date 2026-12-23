import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type RtcpConfig = {
  bind_ip: string;
  port: number;
  max_packet_size: number;
  packet_profile: "sr-sdes";
};

export const rtcpDefaults: RtcpConfig = {
  bind_ip: "0.0.0.0",
  port: 5005,
  max_packet_size: 2048,
  packet_profile: "sr-sdes",
};

export const rtcpCaseLabels: Record<string, string> = lazyGuidanceLabels(() => ({
  SR_SDES: guideText("rtcp.verification.case.sr_sdes"),
  REPORT_BLOCKS: guideText("rtcp.verification.case.report_blocks"),
  SDES_ITEMS: guideText("rtcp.verification.case.sdes_items"),
  PADDING: guideText("rtcp.verification.case.padding"),
  ALL: guideText("rtcp.verification.case.all"),
}));

const configFields = [
  "bind_ip",
  "port",
  "max_packet_size",
  "packet_profile",
] as const;

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function isRtcpConfig(value: unknown): value is RtcpConfig {
  if (!value || typeof value !== "object") return false;
  const config = value as Record<string, unknown>;
  return (
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.max_packet_size === "number" &&
    config.packet_profile === "sr-sdes" &&
    Object.keys(config).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateRtcpConfig(config: RtcpConfig): void {
  if (!isRtcpConfig(config)) {
    throw new Error(
      "RTCP 配置必须包含完整、无多余字段的 bind_ip、port、max_packet_size 和 packet_profile（固定为 sr-sdes）。",
    );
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
      "最大数据报容量必须是 64～65507 之间的整数字节数，包含完整 compound RTCP 数据报；容量无需四字节对齐。",
    );
  }
}

export function sameRtcpConfig(a: RtcpConfig, b: RtcpConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.max_packet_size === b.max_packet_size &&
    a.packet_profile === b.packet_profile
  );
}

export function rtcpDescription(config: RtcpConfig): string {
  const aligned = Math.floor(config.max_packet_size / 4) * 4;
  return `UDP ${config.bind_ip}:${config.port} · 容量 ${config.max_packet_size.toLocaleString()} 字节（四字节对齐上限 ${aligned.toLocaleString()} 字节） · 固定 ${config.packet_profile} profile · 私有回环观察器 127.0.0.1:18082`;
}
