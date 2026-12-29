import {
  guideText,
  lazyGuidanceLabels,
} from "../../../framework/protocol-description.ts";

export type DicomResponseMode =
  | "normal"
  | "store_out_of_resources"
  | "echo_error";

export type DicomConfig = {
  bind_ip: string;
  port: number;
  ae_title: string;
  require_called_ae: boolean;
  tls_enabled: boolean;
  maximum_associations: number;
  maximum_pdu_size: number;
  max_dataset_bytes: number;
  response_mode: DicomResponseMode;
};

export const dicomDefaults: DicomConfig = {
  bind_ip: "0.0.0.0",
  port: 104,
  ae_title: "PLAB_SCP",
  require_called_ae: false,
  tls_enabled: false,
  maximum_associations: 16,
  maximum_pdu_size: 16384,
  max_dataset_bytes: 262144,
  response_mode: "normal",
};

export const dicomCaseLabels: Record<string, string> = lazyGuidanceLabels(
  () => ({
    C_ECHO: guideText("dicom.verification.case.c_echo"),
    C_STORE: guideText("dicom.verification.case.c_store"),
    C_FIND: guideText("dicom.verification.case.c_find"),
    AE_REJECT: guideText("dicom.verification.case.ae_reject"),
    ALL: guideText("dicom.verification.case.all"),
  }),
);

export const dicomResponseModeLabels: Record<DicomResponseMode, string> = {
  normal: "normal（正常响应 0x0000）",
  store_out_of_resources:
    "store_out_of_resources（C-STORE 返回 0xA700 资源不足）",
  echo_error: "echo_error（C-ECHO 返回 0xC000 处理失败）",
};

const configFields = [
  "bind_ip",
  "port",
  "ae_title",
  "require_called_ae",
  "tls_enabled",
  "maximum_associations",
  "maximum_pdu_size",
  "max_dataset_bytes",
  "response_mode",
] as const;

const validResponseModes: readonly string[] = [
  "normal",
  "store_out_of_resources",
  "echo_error",
];

function validIpv4(value: string): boolean {
  const parts = value.split(".");
  return (
    parts.length === 4 &&
    parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
  );
}

export function validAeTitle(value: string): boolean {
  if (value.length < 1 || value.length > 16) return false;
  if (value.trim() !== value) return false;
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || code > 0x7e || value[i] === "\\") return false;
  }
  return true;
}

export function isDicomConfig(value: unknown): value is DicomConfig {
  if (!value || typeof value !== "object") return false;
  const config = value as Record<string, unknown>;
  return (
    typeof config.bind_ip === "string" &&
    typeof config.port === "number" &&
    typeof config.ae_title === "string" &&
    typeof config.require_called_ae === "boolean" &&
    typeof config.tls_enabled === "boolean" &&
    typeof config.maximum_associations === "number" &&
    typeof config.maximum_pdu_size === "number" &&
    typeof config.max_dataset_bytes === "number" &&
    typeof config.response_mode === "string" &&
    validResponseModes.includes(config.response_mode) &&
    Object.keys(config).every((key) =>
      (configFields as readonly string[]).includes(key),
    )
  );
}

export function validateDicomConfig(config: DicomConfig): void {
  if (!isDicomConfig(config)) {
    throw new Error("DICOM 配置不完整或包含未定义的字段。");
  }
  if (!validIpv4(config.bind_ip)) {
    throw new Error("绑定地址必须是有效 IPv4 地址。");
  }
  const first = Number(config.bind_ip.split(".")[0]);
  if ((first >= 224 && first <= 239) || config.bind_ip === "255.255.255.255") {
    throw new Error("绑定地址须为单播 IPv4 地址或 0.0.0.0，不能使用组播或广播地址。");
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("DICOM 端口必须是 1～65535 之间的整数。");
  }
  if (!validAeTitle(config.ae_title)) {
    throw new Error(
      "AE Title 须为 1～16 个可见 ASCII 字符，不能包含首尾空格、反斜杠或控制字符。",
    );
  }
  if (
    !Number.isInteger(config.maximum_associations) ||
    config.maximum_associations < 1 ||
    config.maximum_associations > 64
  ) {
    throw new Error("最大并发关联数必须是 1～64 之间的整数。");
  }
  if (
    !Number.isInteger(config.maximum_pdu_size) ||
    config.maximum_pdu_size < 4096 ||
    config.maximum_pdu_size > 131072
  ) {
    throw new Error("最大 PDU 大小必须是 4096～131072 字节之间的整数。");
  }
  if (
    !Number.isInteger(config.max_dataset_bytes) ||
    config.max_dataset_bytes < 4096 ||
    config.max_dataset_bytes > 4194304
  ) {
    throw new Error("最大数据集上限必须是 4096～4194304 字节之间的整数。");
  }
}

export function sameDicomConfig(a: DicomConfig, b: DicomConfig): boolean {
  return (
    a.bind_ip === b.bind_ip &&
    a.port === b.port &&
    a.ae_title === b.ae_title &&
    a.require_called_ae === b.require_called_ae &&
    a.tls_enabled === b.tls_enabled &&
    a.maximum_associations === b.maximum_associations &&
    a.maximum_pdu_size === b.maximum_pdu_size &&
    a.max_dataset_bytes === b.max_dataset_bytes &&
    a.response_mode === b.response_mode
  );
}

export function dicomDescription(config: DicomConfig): string {
  const scheme = config.tls_enabled ? "dicom+tls" : "dicom";
  const aePolicy = config.require_called_ae
    ? "严格校验 Called AE"
    : "接受任意 Called AE";
  return `${scheme}://${config.bind_ip}:${config.port} · AE ${config.ae_title} · ${aePolicy} · 模式 ${config.response_mode} · 最大关联 ${config.maximum_associations} · PDU ${config.maximum_pdu_size} B · 数据集上限 ${config.max_dataset_bytes} B`;
}
