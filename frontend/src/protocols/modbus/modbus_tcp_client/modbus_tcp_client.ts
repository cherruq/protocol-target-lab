export type ModbusFunctionCode =
  | "fc01_read_coils"
  | "fc02_read_discrete_inputs"
  | "fc03_read_holding_registers"
  | "fc04_read_input_registers"
  | "fc05_write_single_coil"
  | "fc06_write_single_register";

export const modbusFunctionLabels: Record<ModbusFunctionCode, string> = {
  fc01_read_coils: "FC01 读线圈（Read Coils）",
  fc02_read_discrete_inputs: "FC02 读离散量输入（Read Discrete Inputs）",
  fc03_read_holding_registers: "FC03 读保持寄存器（Read Holding Registers）",
  fc04_read_input_registers: "FC04 读输入寄存器（Read Input Registers）",
  fc05_write_single_coil: "FC05 写单个线圈（Write Single Coil）",
  fc06_write_single_register: "FC06 写单个寄存器（Write Single Register）",
};

export const MODBUS_FUNCTIONS: ModbusFunctionCode[] = [
  "fc01_read_coils",
  "fc02_read_discrete_inputs",
  "fc03_read_holding_registers",
  "fc04_read_input_registers",
  "fc05_write_single_coil",
  "fc06_write_single_register",
];

export type RequestForm = {
  host: string;
  port: number;
  unit_id: number;
  function_code: ModbusFunctionCode;
  address: number;
  quantity: number;
  write_value: boolean | number;
  timeout_ms: number;
  count: number;
  interval_ms: number;
};

export type AttemptError = {
  kind: string;
  message: string;
};

export type AttemptSummary = {
  number: number;
  responded: boolean;
  exception_code: number | null;
  exception_name: string | null;
  elapsed_ms: number;
  values: (number | boolean)[];
  error: AttemptError | null;
};

export type Attempt = {
  responded: boolean;
  exception_code: number | null;
  exception_name: string | null;
  elapsed_ms: number;
  values: (number | boolean)[];
  error: AttemptError | null;
};

export type Run = {
  durability_unconfirmed: boolean;
  status: "running" | "stopping" | "stopped" | "completed";
  count: number;
  started: number;
  received: number;
  failed: number;
  in_flight: boolean;
  attempts: AttemptSummary[];
  last: Attempt | null;
};

export type Limits = {
  function_codes: ModbusFunctionCode[];
  min_unit_id: number;
  max_unit_id: number;
  max_read_quantity: number;
  min_timeout_ms: number;
  max_timeout_ms: number;
  min_count: number;
  max_count: number;
  min_interval_ms: number;
  max_interval_ms: number;
};

export type Workspace = {
  role_id: string;
  session_id: string;
  status: string;
  error: string | null;
  limits: Limits;
  last_form: RequestForm | null;
  storage_error: boolean;
  current: Run | null;
};

export const initialForm: RequestForm = {
  host: "127.0.0.1",
  port: 502,
  unit_id: 1,
  function_code: "fc03_read_holding_registers",
  address: 0,
  quantity: 4,
  write_value: 0,
  timeout_ms: 2000,
  count: 1,
  interval_ms: 0,
};

export function isReadFunction(fc: ModbusFunctionCode): boolean {
  return (
    fc === "fc01_read_coils" ||
    fc === "fc02_read_discrete_inputs" ||
    fc === "fc03_read_holding_registers" ||
    fc === "fc04_read_input_registers"
  );
}

export function normalizeWriteValueForFunction(
  fc: ModbusFunctionCode,
  current: boolean | number,
): boolean | number {
  if (fc === "fc05_write_single_coil") {
    return typeof current === "boolean" ? current : Boolean(current);
  }
  if (fc === "fc06_write_single_register") {
    return typeof current === "number" && Number.isFinite(current)
      ? current
      : current
        ? 1
        : 0;
  }
  return typeof current === "boolean"
    ? current
    : Number.isFinite(current)
      ? current
      : 0;
}

export function prepareOutgoingForm(
  form: RequestForm,
  repeat: boolean,
): RequestForm {
  const readMode = isReadFunction(form.function_code);
  return {
    ...form,
    count: repeat ? form.count : 1,
    quantity: readMode ? form.quantity : 1,
    // Only normalize unused write_value on read functions; active write functions
    // must pass form.write_value unmodified so blank/NaN FC06 fails fast.
    write_value: readMode
      ? normalizeWriteValueForFunction(form.function_code, form.write_value)
      : form.write_value,
  };
}

export function validateForm(
  form: RequestForm,
  limits?: Limits,
): string | null {
  const host = form.host.trim();
  if (
    !host ||
    host !== form.host ||
    host.length > 253 ||
    /[\s/@\\]/.test(host) ||
    host === "0.0.0.0" ||
    host === "255.255.255.255"
  ) {
    return "目标主机必须是有效的单播 IP 地址或主机名（不含协议前缀与空白）。";
  }
  if (!Number.isInteger(form.port) || form.port < 1 || form.port > 65535) {
    return "目标端口必须是 1 到 65535 之间的整数。";
  }
  const minUnit = limits?.min_unit_id ?? 1;
  const maxUnit = limits?.max_unit_id ?? 247;
  if (
    !Number.isInteger(form.unit_id) ||
    form.unit_id < minUnit ||
    form.unit_id > maxUnit
  ) {
    return `站号 unit_id 必须在 ${minUnit} 到 ${maxUnit} 之间。`;
  }
  if (!MODBUS_FUNCTIONS.includes(form.function_code)) {
    return "请选择受支持的 Modbus 功能码。";
  }
  if (
    !Number.isInteger(form.address) ||
    form.address < 0 ||
    form.address > 65535
  ) {
    return "起始地址必须是 0 到 65535 之间的整数。";
  }
  const maxQty = limits?.max_read_quantity ?? 125;
  if (
    !Number.isInteger(form.quantity) ||
    form.quantity < 1 ||
    form.quantity > maxQty
  ) {
    return `读取数量必须在 1 到 ${maxQty} 之间。`;
  }
  if (isReadFunction(form.function_code) && form.address + form.quantity > 65536) {
    return "起始地址与读取数量之和不能超过 65536。";
  }
  if (form.function_code === "fc05_write_single_coil") {
    if (typeof form.write_value !== "boolean") {
      return "FC05 写单个线圈的写入值必须为布尔值。";
    }
  } else if (form.function_code === "fc06_write_single_register") {
    if (
      typeof form.write_value !== "number" ||
      !Number.isInteger(form.write_value) ||
      form.write_value < 0 ||
      form.write_value > 65535
    ) {
      return "FC06 写单个寄存器的写入值必须是 0 到 65535 之间的整数。";
    }
  }
  const minTimeout = limits?.min_timeout_ms ?? 200;
  const maxTimeout = limits?.max_timeout_ms ?? 15000;
  if (
    !Number.isInteger(form.timeout_ms) ||
    form.timeout_ms < minTimeout ||
    form.timeout_ms > maxTimeout
  ) {
    return `超时时间必须在 ${minTimeout} 到 ${maxTimeout} 毫秒之间。`;
  }
  const minCount = limits?.min_count ?? 1;
  const maxCount = limits?.max_count ?? 100;
  if (
    !Number.isInteger(form.count) ||
    form.count < minCount ||
    form.count > maxCount
  ) {
    return `发送次数必须在 ${minCount} 到 ${maxCount} 之间。`;
  }
  const minInterval = limits?.min_interval_ms ?? 0;
  const maxInterval = limits?.max_interval_ms ?? 5000;
  if (
    !Number.isInteger(form.interval_ms) ||
    form.interval_ms < minInterval ||
    form.interval_ms > maxInterval
  ) {
    return `发送间隔必须在 ${minInterval} 到 ${maxInterval} 毫秒之间。`;
  }
  return null;
}

export function formatValues(values: (number | boolean)[]): string {
  if (!values.length) return "[]";
  return `[${values.map((v) => (typeof v === "boolean" ? (v ? "ON" : "OFF") : String(v))).join(", ")}]`;
}
