export type HttpHeader = { name: string; value: string };

export type RequestForm = {
  method: string;
  url: string;
  headers: HttpHeader[];
  body: string;
  timeout_ms: number;
  count: number;
  interval_ms: number;
};

export const initialForm: RequestForm = {
  method: "GET",
  url: "",
  headers: [],
  body: "",
  timeout_ms: 10000,
  count: 10,
  interval_ms: 1000,
};

export type Limits = {
  methods: string[];
  url_bytes: number;
  body_bytes: number;
  header_count: number;
  header_bytes: number;
  max_count: number;
  max_interval_ms: number;
  max_timeout_ms: number;
  submission_bytes: number;
};

type AttemptError = { kind: string; message: string };
type Attempt = {
  status_code: number | null;
  elapsed_ms: number;
  error: AttemptError | null;
};

export type Run = {
  durability_unconfirmed: boolean;
  status: "running" | "stopping" | "completed" | "stopped";
  count: number;
  started: number;
  received: number;
  failed: number;
  in_flight: boolean;
  attempts: (Attempt & { number: number })[];
  last:
    | (Attempt & {
        headers: HttpHeader[];
        headers_truncated: boolean;
        body: string;
        body_encoding: "text" | "hex";
        body_truncated: boolean;
      })
    | null;
};

export type Workspace = {
  role_id: string;
  status: string;
  session_id: string;
  limits: Limits;
  last_form: RequestForm | null;
  storage_error: boolean;
  current: Run | null;
};

const protectedNames = new Set([
  "authorization",
  "proxy-authorization",
  "cookie",
  "set-cookie",
]);

export function clearCredentials(form: RequestForm): RequestForm {
  return {
    ...form,
    headers: form.headers.map((header) =>
      protectedNames.has(header.name.toLowerCase())
        ? { ...header, value: "" }
        : header,
    ),
  };
}

export function splitTarget(
  url: string,
): { base_url: string; relative_url: string } | null {
  const base_url = /^https?:\/\/[^/?#]+/i.exec(url)?.[0];
  if (
    !base_url ||
    /[@\\\x00-\x20\x7f]/.test(base_url) ||
    /[\\#\x00-\x20\x7f]/.test(url)
  )
    return null;
  const suffix = url.slice(base_url.length);
  if (suffix.startsWith("//")) return null;
  try {
    if (!new URL(url).hostname) return null;
  } catch {
    return null;
  }
  return {
    base_url,
    relative_url: suffix.startsWith("/") ? suffix : `/${suffix}`,
  };
}

export function roleRequest(form: RequestForm) {
  const { url, ...fields } = form;
  const target = splitTarget(url);
  return target && { ...fields, ...target };
}

export function validateForm(form: RequestForm, limits: Limits) {
  const length = (text: string) => new TextEncoder().encode(text).length;
  if (!limits.methods.includes(form.method)) return "请选择支持的 HTTP 方法。";
  const input = roleRequest(form);
  if (!input || length(input.base_url + input.relative_url) > limits.url_bytes)
    return "请输入完整的 HTTP/HTTPS URL。凭据请填写在请求头。";
  if (length(form.body) > limits.body_bytes) return "请求正文超过大小上限。";
  if (
    form.headers.length > limits.header_count ||
    form.headers.reduce(
      (size, header) => size + length(header.name) + length(header.value),
      0,
    ) > limits.header_bytes
  )
    return "请求头超过数量或大小上限。";
  if (
    !Number.isInteger(form.timeout_ms) ||
    form.timeout_ms < 1 ||
    form.timeout_ms > limits.max_timeout_ms
  )
    return `超时请输入 1 至 ${limits.max_timeout_ms} 毫秒。`;
  if (
    !Number.isInteger(form.count) ||
    form.count < 1 ||
    form.count > limits.max_count
  )
    return `次数请输入 1 至 ${limits.max_count}。`;
  if (
    !Number.isInteger(form.interval_ms) ||
    form.interval_ms < 0 ||
    form.interval_ms > limits.max_interval_ms
  )
    return `间隔请输入 0 至 ${limits.max_interval_ms} 毫秒。`;
  if (
    length(JSON.stringify({ operation: "send", input })) >
    limits.submission_bytes
  )
    return "请求 JSON 超过大小上限。";
  return "";
}
