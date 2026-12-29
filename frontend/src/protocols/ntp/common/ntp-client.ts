export type NtpClientSpec = {
  displayName: string;
  profile: "ntp" | "sntp";
  rfcLabel: string;
  allowedVersions: readonly number[];
  defaultVersion: number;
  defaultPort: number;
  requestHeading: string;
  subtitle: string;
};

export type RequestForm = {
  host: string;
  port: number;
  version: number;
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
  version: number | null;
  mode: number | null;
  stratum: number | null;
  leap: number | null;
  ref_id: string | null;
  offset_ms: number | null;
  delay_ms: number | null;
  root_delay_ms: number | null;
  root_dispersion_ms: number | null;
  tx_timestamp: string | null;
  elapsed_ms: number;
  error: AttemptError | null;
};

export type Attempt = {
  responded: boolean;
  version: number | null;
  mode: number | null;
  stratum: number | null;
  leap: number | null;
  ref_id: string | null;
  offset_ms: number | null;
  delay_ms: number | null;
  root_delay_ms: number | null;
  root_dispersion_ms: number | null;
  tx_timestamp: string | null;
  elapsed_ms: number;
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
  versions: number[];
  default_version: number;
  default_port: number;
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

export function initialFormFor(spec: NtpClientSpec): RequestForm {
  return {
    host: "127.0.0.1",
    port: spec.defaultPort,
    version: spec.defaultVersion,
    timeout_ms: 2000,
    count: 1,
    interval_ms: 0,
  };
}

export function prepareOutgoingForm(
  form: RequestForm,
  repeat: boolean,
): RequestForm {
  return {
    ...form,
    count: repeat ? form.count : 1,
  };
}

export function validateForm(
  form: RequestForm,
  spec: NtpClientSpec,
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
  const versions = limits?.versions ?? spec.allowedVersions;
  if (!Number.isInteger(form.version) || !versions.includes(form.version)) {
    return `协议版本必须为 ${versions.map((v) => `v${v}`).join(" / ")}。`;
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

export function formatMetricMs(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "—";
  return `${value.toFixed(3)} ms`;
}

export function formatAttemptLine(attempt: AttemptSummary): string {
  if (attempt.error) {
    return `错误 (${attempt.error.kind}): ${attempt.error.message} · ${attempt.elapsed_ms} ms`;
  }
  return [
    `v${attempt.version ?? "?"}`,
    `mode=${attempt.mode ?? "?"}`,
    `stratum=${attempt.stratum ?? "?"}`,
    `leap=${attempt.leap ?? "?"}`,
    `ref=${attempt.ref_id ?? "—"}`,
    `offset=${formatMetricMs(attempt.offset_ms)}`,
    `delay=${formatMetricMs(attempt.delay_ms)}`,
    `rootDelay=${formatMetricMs(attempt.root_delay_ms)}`,
    `rootDisp=${formatMetricMs(attempt.root_dispersion_ms)}`,
    `tx=${attempt.tx_timestamp ?? "—"}`,
    `${attempt.elapsed_ms} ms`,
  ].join(" · ");
}
