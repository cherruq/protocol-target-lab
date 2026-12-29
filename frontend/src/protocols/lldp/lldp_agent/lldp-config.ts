export type LldpConfig = {
  system_name: string;
  system_description: string;
  port_description: string;
  tx_interval: number;
  tx_hold: number;
  receive_only: boolean;
  agent_mac: string;
  test_peer_mac: string;
};

export const lldpDefaults: LldpConfig = {
  system_name: "plab-lldp-agent",
  system_description: "Protocol Target Lab LLDP Agent",
  port_description: "lab-data-0",
  tx_interval: 5,
  tx_hold: 4,
  receive_only: false,
  agent_mac: "02:42:ac:11:88:cc",
  test_peer_mac: "02:42:ac:11:88:cd",
};

export const lldpCaseLabels: Record<string, string> = {
  ALL: "完整验证套件（ALL · 3 项检查）",
  RX_ADVERTISEMENT: "通告 TLV / 静默验证（RX_ADVERTISEMENT）",
  TX_NEIGHBOR_DISCOVERY: "邻居发现与 TTL=0 清理（TX_NEIGHBOR_DISCOVERY）",
  MALFORMED_RESILIENCE: "异常帧健壮性验证（MALFORMED_RESILIENCE）",
};

const SYSTEM_NAME_RE = /^[A-Za-z0-9._-]{1,64}$/;
const MAC_RE = /^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$/;
const FORBIDDEN_TEXT_CHARS = /["'\\;$|&<>(){}`?]/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

export function normalizeMac(value: string): string | null {
  if (!MAC_RE.test(value)) return null;
  const bytes = value.split(":").map((part) => Number.parseInt(part, 16));
  if ((bytes[0] & 1) !== 0 || bytes.every((b) => b === 0)) return null;
  return value.toLowerCase();
}

export function isLldpConfig(value: unknown): value is LldpConfig {
  if (!isRecord(value)) return false;
  return (
    typeof value.system_name === "string" &&
    typeof value.system_description === "string" &&
    typeof value.port_description === "string" &&
    typeof value.tx_interval === "number" &&
    Number.isInteger(value.tx_interval) &&
    typeof value.tx_hold === "number" &&
    Number.isInteger(value.tx_hold) &&
    typeof value.receive_only === "boolean" &&
    typeof value.agent_mac === "string" &&
    typeof value.test_peer_mac === "string"
  );
}

export function sameLldpConfig(a: LldpConfig, b: LldpConfig): boolean {
  return (
    a.system_name === b.system_name &&
    a.system_description === b.system_description &&
    a.port_description === b.port_description &&
    a.tx_interval === b.tx_interval &&
    a.tx_hold === b.tx_hold &&
    a.receive_only === b.receive_only &&
    a.agent_mac.toLowerCase() === b.agent_mac.toLowerCase() &&
    a.test_peer_mac.toLowerCase() === b.test_peer_mac.toLowerCase()
  );
}

function validateSafeAscii(value: string, label: string, maxLen: number): void {
  if (!value || value.trim() !== value || value.length > maxLen) {
    throw new Error(
      `${label}须为 1～${maxLen} 字节可打印 ASCII，且首尾不能包含空白。`,
    );
  }
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || code > 0x7e) {
      throw new Error(`${label}仅允许可打印 ASCII 字符（0x20～0x7E）。`);
    }
  }
  if (FORBIDDEN_TEXT_CHARS.test(value)) {
    throw new Error(`${label}不能包含引号、问号（?）、反斜杠或 Shell 元字符。`);
  }
}

export function validateLldpConfig(config: LldpConfig): void {
  if (!SYSTEM_NAME_RE.test(config.system_name)) {
    throw new Error(
      "系统名称（system_name）须为 1～64 个 ASCII 字母、数字、.、_ 或 -。",
    );
  }
  validateSafeAscii(config.system_description, "系统描述（system_description）", 128);
  validateSafeAscii(config.port_description, "端口描述（port_description）", 64);
  if (
    !Number.isInteger(config.tx_interval) ||
    config.tx_interval < 1 ||
    config.tx_interval > 300
  ) {
    throw new Error("发送间隔（tx_interval）须为 1～300 秒的整数。");
  }
  if (
    !Number.isInteger(config.tx_hold) ||
    config.tx_hold < 2 ||
    config.tx_hold > 10
  ) {
    throw new Error("保持倍数（tx_hold）须为 2～10 的整数。");
  }
  const agentMac = normalizeMac(config.agent_mac);
  if (!agentMac) {
    throw new Error("Agent MAC（agent_mac）须为非零单播 MAC 地址。");
  }
  const peerMac = normalizeMac(config.test_peer_mac);
  if (!peerMac) {
    throw new Error("验证对端 MAC（test_peer_mac）须为非零单播 MAC 地址。");
  }
  if (agentMac === peerMac) {
    throw new Error("Agent MAC 与验证对端 MAC 不能相同。");
  }
}

export function lldpDescription(config: LldpConfig): string {
  const ttl = config.tx_interval * config.tx_hold;
  const mode = config.receive_only ? "只接收（rx-only）" : `收发（每 ${config.tx_interval}s，TTL ${ttl}s）`;
  return `${config.system_name} · ${mode} · 端口 ${config.port_description} · Agent ${config.agent_mac.toLowerCase()} / Peer ${config.test_peer_mac.toLowerCase()}`;
}

export function quoteShellCommand(argv: string[]): string {
  return argv
    .map((arg) =>
      /^[A-Za-z0-9_./:@=+-]+$/.test(arg)
        ? arg
        : `'${arg.replaceAll("'", "'\\''")}'`,
    )
    .join(" ");
}

export function boundedPreview(
  value: unknown,
  limit = 6000,
): { text: string; truncated: boolean; originalCharacters: number } {
  const text = JSON.stringify(value, null, 2);
  if (text.length <= limit) {
    return { text, truncated: false, originalCharacters: text.length };
  }
  return {
    text: `${text.slice(0, limit)}\n…（已截断）`,
    truncated: true,
    originalCharacters: text.length,
  };
}
