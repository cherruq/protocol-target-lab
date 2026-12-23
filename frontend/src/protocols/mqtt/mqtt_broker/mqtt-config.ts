import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type MqttConfig = {
  bind_ip: string;
  port: number;
  max_connections: number;
  max_packet_size: number;
};

export const mqttDefaults: MqttConfig = {
  bind_ip: "0.0.0.0",
  port: 18883,
  max_connections: 32,
  max_packet_size: 1048576,
};

export const mqttCaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    MQTT311_QOS0: guideText("mqtt.verification.case.mqtt311_qos0"),
    MQTT311_QOS1: guideText("mqtt.verification.case.mqtt311_qos1"),
    MQTT311_QOS2: guideText("mqtt.verification.case.mqtt311_qos2"),
    MQTT5_QOS0: guideText("mqtt.verification.case.mqtt5_qos0"),
    MQTT5_QOS1: guideText("mqtt.verification.case.mqtt5_qos1"),
    MQTT5_QOS2: guideText("mqtt.verification.case.mqtt5_qos2"),
    ALL: guideText("mqtt.verification.case.all"),
  }),
);

const configFields = [
  "bind_ip",
  "port",
  "max_connections",
  "max_packet_size",
] as const;

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value && typeof value === "object" && !Array.isArray(value));
}

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function isMqttConfig(value: unknown): value is MqttConfig {
  if (!isRecord(value)) return false;
  return (
    typeof value.bind_ip === "string" &&
    typeof value.port === "number" &&
    typeof value.max_connections === "number" &&
    typeof value.max_packet_size === "number" &&
    Object.keys(value).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateMqttConfig(config: MqttConfig): void {
  if (!isMqttConfig(config)) {
    throw new Error("MQTT 配置不完整或包含未定义的字段。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是有效 IPv4 地址。");
  }
  const first = Number(config.bind_ip.split(".")[0]);
  if ((first >= 224 && first <= 239) || config.bind_ip === "255.255.255.255") {
    throw new Error(
      "绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。",
    );
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("TCP 端口必须是 1～65535 之间的整数。");
  }
  if (
    !Number.isInteger(config.max_connections) ||
    config.max_connections < 1 ||
    config.max_connections > 128
  ) {
    throw new Error("最大连接数必须是 1～128 之间的整数。");
  }
  if (
    !Number.isInteger(config.max_packet_size) ||
    config.max_packet_size < 128 ||
    config.max_packet_size > 1048576
  ) {
    throw new Error(
      "最大报文必须是 128～1048576 之间的整数字节数，按完整 MQTT 报文计数。",
    );
  }
}

export function sameMqttConfig(a: MqttConfig, b: MqttConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.max_connections === b.max_connections &&
    a.max_packet_size === b.max_packet_size
  );
}

export function mqttDescription(config: MqttConfig): string {
  return `TCP ${config.bind_ip}:${config.port} · 最多 ${config.max_connections} 个连接 · 完整报文最大 ${config.max_packet_size.toLocaleString()} 字节`;
}
