export type ModbusResponseMode = "normal" | "illegal_function" | "slave_busy";

export type ModbusServerConfig = {
  bind_ip: string;
  port: number;
  unit_id: number;
  allow_write: boolean;
  holding_register_seed: number[];
  max_connections: number;
  response_mode: ModbusResponseMode;
};

export type ModbusServerSpec = {
  displayName: string;
  framer: "socket" | "rtu" | "ascii";
  scheme: string;
  defaultPort: number;
  path: string;
  transportLabel: string;
  overviewGuideId: string;
  serialSymlink?: string;
};

export const modbusResponseModeLabels: Record<ModbusResponseMode, string> = {
  normal: "正常响应（normal）",
  illegal_function: "异常 0x01 非法功能（illegal_function）",
  slave_busy: "异常 0x06 从站忙（slave_busy）",
};

export const modbusCaseLabels: Record<string, string> = {
  ALL: "全部只读校验（ALL）",
  READ_REGISTERS: "读寄存器与位校验（FC01–FC04）",
  EXCEPTION_CHECK: "异常码校验（0x02 / 禁写）",
  WRITE_ROUNDTRIP: "写回读还原校验（FC05 / FC06）",
};

const IPV4_RE = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;

function isValidBindIp(value: string): boolean {
  if (!value || value.trim() !== value) return false;
  const match = IPV4_RE.exec(value);
  if (!match) return false;
  const octets = match.slice(1).map((part) => {
    if (part.length > 1 && part.startsWith("0")) return -1;
    return Number(part);
  });
  if (octets.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) {
    return false;
  }
  if (octets[0] >= 224 && octets[0] <= 239) return false;
  if (octets.every((n) => n === 255)) return false;
  return true;
}

export function isModbusServerConfig(
  value: unknown,
): value is ModbusServerConfig {
  if (!value || typeof value !== "object") return false;
  const cfg = value as Record<string, unknown>;
  return (
    typeof cfg.bind_ip === "string" &&
    typeof cfg.port === "number" &&
    typeof cfg.unit_id === "number" &&
    typeof cfg.allow_write === "boolean" &&
    Array.isArray(cfg.holding_register_seed) &&
    cfg.holding_register_seed.every((item) => typeof item === "number") &&
    typeof cfg.max_connections === "number" &&
    (cfg.response_mode === "normal" ||
      cfg.response_mode === "illegal_function" ||
      cfg.response_mode === "slave_busy")
  );
}

export function sameModbusServerConfig(
  left: ModbusServerConfig,
  right: ModbusServerConfig,
): boolean {
  return (
    left.bind_ip === right.bind_ip &&
    left.port === right.port &&
    left.unit_id === right.unit_id &&
    left.allow_write === right.allow_write &&
    left.max_connections === right.max_connections &&
    left.response_mode === right.response_mode &&
    left.holding_register_seed.length === right.holding_register_seed.length &&
    left.holding_register_seed.every(
      (value, idx) => Object.is(value, right.holding_register_seed[idx]),
    )
  );
}

export function validateModbusServerConfig(config: ModbusServerConfig): void {
  if (!isValidBindIp(config.bind_ip)) {
    throw new Error(
      "绑定 IPv4 地址无效：请填写有效的单播 IPv4 地址或 0.0.0.0（不能为组播或广播地址）。",
    );
  }
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    throw new Error("监听端口必须为 1 到 65535 之间的整数。");
  }
  if (
    !Number.isInteger(config.unit_id) ||
    config.unit_id < 1 ||
    config.unit_id > 247
  ) {
    throw new Error("站号 unit_id 必须为 1 到 247 之间的整数。");
  }
  if (
    !Array.isArray(config.holding_register_seed) ||
    config.holding_register_seed.length < 1 ||
    config.holding_register_seed.length > 16
  ) {
    throw new Error("保持寄存器初始值必须包含 1 到 16 个 0–65535 之间的整数。");
  }
  for (const reg of config.holding_register_seed) {
    if (!Number.isInteger(reg) || reg < 0 || reg > 65535) {
      throw new Error("保持寄存器初始值每项必须为 0 到 65535 之间的整数。");
    }
  }
  if (
    !Number.isInteger(config.max_connections) ||
    config.max_connections < 1 ||
    config.max_connections > 100
  ) {
    throw new Error("最大并发连接数必须为 1 到 100 之间的整数。");
  }
  if (
    config.response_mode !== "normal" &&
    config.response_mode !== "illegal_function" &&
    config.response_mode !== "slave_busy"
  ) {
    throw new Error("不支持的响应模式。");
  }
}

export function formatSeedRegisters(values: number[]): string {
  return values.map((v) => (Number.isFinite(v) ? String(v) : "")).join(", ");
}

export function parseSeedRegisters(text: string): number[] {
  const trimmed = text.trim();
  if (!trimmed) return [];
  return trimmed.split(/[\s,]+/).map((token) => {
    if (!/^\d+$/.test(token)) return Number.NaN;
    return Number(token);
  });
}

export function modbusDescription(
  spec: ModbusServerSpec,
  config: ModbusServerConfig,
): string {
  const writeState = config.allow_write ? "允许写入（内存态）" : "只读（写入返回 0x01）";
  return `${spec.transportLabel} · 站号 ${config.unit_id} · ${writeState} · 保持寄存器 ${config.holding_register_seed.length} 项 · 最大连接 ${config.max_connections} · ${modbusResponseModeLabels[config.response_mode]}`;
}
