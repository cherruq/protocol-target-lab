import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type Iec101Serial = {
  baud_rate: number;
  data_bits: number;
  parity: string;
  stop_bits: number;
};

export type Iec101Point = {
  ioa: number;
  value: boolean;
};

export type Iec101Channel = {
  port: number;
  link_address: number;
  originator_address: number;
  common_address: number;
  single_char_ack: boolean;
  point: Iec101Point;
};

export type Iec101Config = {
  wire_profile: "iec101-unbalanced-dual";
  bind_ip: string;
  serial: Iec101Serial;
  single: Iec101Channel;
  double: Iec101Channel;
};

export const iec101Defaults: Iec101Config = {
  wire_profile: "iec101-unbalanced-dual",
  bind_ip: "0.0.0.0",
  serial: { baud_rate: 9600, data_bits: 8, parity: "N", stop_bits: 1 },
  single: {
    port: 24741,
    link_address: 1,
    originator_address: 0,
    common_address: 1,
    single_char_ack: false,
    point: { ioa: 1, value: true },
  },
  double: {
    port: 24742,
    link_address: 4660,
    originator_address: 7,
    common_address: 513,
    single_char_ack: false,
    point: { ioa: 1, value: true },
  },
};

export const iec101CaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    RESET_STATUS: guideText("iec101.verification.case.reset_status"),
    CLASS2: guideText("iec101.verification.case.class2"),
    GI: guideText("iec101.verification.case.gi"),
    STREAM: guideText("iec101.verification.case.stream"),
    ALL: guideText("iec101.verification.case.all"),
  }),
);

export const iec101PathLabels: Record<string, string> = {
  dual: "双通道并发（dual）",
  single: "单字节通道（single · 1/1/1/1）",
  double: "双字节通道（double · 2/2/2/3）",
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value && typeof value === "object" && !Array.isArray(value));
}

function hasExactKeys(
  value: Record<string, unknown>,
  expected: readonly string[],
): boolean {
  const keys = Object.keys(value);
  return (
    keys.length === expected.length &&
    keys.every((key) => expected.includes(key))
  );
}

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

function isChannel(value: unknown): value is Iec101Channel {
  return (
    isRecord(value) &&
    hasExactKeys(value, [
      "port",
      "link_address",
      "originator_address",
      "common_address",
      "single_char_ack",
      "point",
    ]) &&
    ["port", "link_address", "originator_address", "common_address"].every(
      (key) => typeof value[key] === "number",
    ) &&
    typeof value.single_char_ack === "boolean" &&
    isRecord(value.point) &&
    hasExactKeys(value.point, ["ioa", "value"]) &&
    typeof value.point.ioa === "number" &&
    typeof value.point.value === "boolean"
  );
}

export function isIec101Config(value: unknown): value is Iec101Config {
  return (
    isRecord(value) &&
    hasExactKeys(value, [
      "wire_profile",
      "bind_ip",
      "serial",
      "single",
      "double",
    ]) &&
    value.wire_profile === "iec101-unbalanced-dual" &&
    typeof value.bind_ip === "string" &&
    isRecord(value.serial) &&
    hasExactKeys(value.serial, [
      "baud_rate",
      "data_bits",
      "parity",
      "stop_bits",
    ]) &&
    value.serial.baud_rate === 9600 &&
    value.serial.data_bits === 8 &&
    value.serial.parity === "N" &&
    value.serial.stop_bits === 1 &&
    isChannel(value.single) &&
    isChannel(value.double)
  );
}

export function validateIec101Config(config: Iec101Config): void {
  if (!isIec101Config(config)) {
    throw new Error(
      "IEC 101 配置必须包含固定双通道 profile、9600/8/N/1 软件串口参数及两个完整通道。",
    );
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
  for (const kind of ["single", "double"] as const) {
    const channel = config[kind];
    const name = kind === "single" ? "单字节通道" : "双字节通道";
    const max = kind === "single" ? 254 : 65534;
    const maxIoa = kind === "single" ? 255 : 16777215;
    for (const [key, low, high, label] of [
      ["port", 1, 65535, "TCP 端口"],
      ["link_address", 1, max, "链路地址"],
      ["common_address", 1, max, "公共地址 CA"],
      ["originator_address", 0, kind === "single" ? 0 : 255, "发起地址 OA"],
    ] as const) {
      if (
        !Number.isInteger(channel[key]) ||
        channel[key] < low ||
        channel[key] > high
      ) {
        throw new Error(`${name}的${label}必须是 ${low}～${high} 之间的整数。`);
      }
    }
    if (
      !Number.isInteger(channel.point.ioa) ||
      channel.point.ioa < 1 ||
      channel.point.ioa > maxIoa
    ) {
      throw new Error(`${name}的单点 IOA 必须是 1～${maxIoa} 之间的整数。`);
    }
  }
  if (config.single.port === config.double.port) {
    throw new Error("IEC 101 两个通道的 TCP 端口必须不同。");
  }
}

export function updateIec101Channel(
  config: Iec101Config,
  kind: "single" | "double",
  patch: Partial<Omit<Iec101Channel, "point">> & {
    point?: Partial<Iec101Point>;
  },
): Iec101Config {
  return {
    ...config,
    [kind]: {
      ...config[kind],
      ...patch,
      point: { ...config[kind].point, ...patch.point },
    },
  };
}

export function sameIec101Config(a: Iec101Config, b: Iec101Config): boolean {
  return (
    a.wire_profile === b.wire_profile &&
    a.bind_ip === b.bind_ip &&
    a.serial.baud_rate === b.serial.baud_rate &&
    a.serial.data_bits === b.serial.data_bits &&
    a.serial.parity === b.serial.parity &&
    a.serial.stop_bits === b.serial.stop_bits &&
    (["single", "double"] as const).every(
      (key) =>
        a[key].port === b[key].port &&
        a[key].link_address === b[key].link_address &&
        a[key].originator_address === b[key].originator_address &&
        a[key].common_address === b[key].common_address &&
        a[key].single_char_ack === b[key].single_char_ack &&
        a[key].point.ioa === b[key].point.ioa &&
        a[key].point.value === b[key].point.value,
    )
  );
}

export function iec101Description(config: Iec101Config): string {
  return (["single", "double"] as const)
    .map((kind) => {
      const c = config[kind];
      const widths = kind === "single" ? "1/1/1/1" : "2/2/2/3";
      const oa =
        kind === "single" ? "OA 不编码" : `OA ${c.originator_address}`;
      return (
        `${kind}（${widths}）TCP ${config.bind_ip}:${c.port} · ` +
        `link ${c.link_address} / CA ${c.common_address} / ${oa} / ` +
        `IOA ${c.point.ioa}=${c.point.value} / E5 ${c.single_char_ack ? "开" : "关"}`
      );
    })
    .join("；");
}
