export const clientEndpoint = "/api/clients/http-client";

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
  method: "GET", url: "", headers: [], body: "", timeout_ms: 10000,
  count: 10, interval_ms: 1000,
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

export type Receipt = {
  request_id: string;
  session_id: string;
  run_id: string;
  durability_unconfirmed: boolean;
  run_available?: boolean;
};

type AttemptError = { kind: string; message: string };
type Attempt = { status_code: number | null; elapsed_ms: number; error: AttemptError | null };

export type Run = Receipt & {
  status: "running" | "stopping" | "completed" | "stopped";
  count: number;
  started: number;
  received: number;
  failed: number;
  in_flight: boolean;
  attempts: (Attempt & { number: number })[];
  last: (Attempt & {
    headers: HttpHeader[];
    headers_truncated: boolean;
    body: string;
    body_encoding: "text" | "hex";
    body_truncated: boolean;
  }) | null;
};

export type Workspace = {
  session_id: string;
  limits: Limits;
  last_form: RequestForm | null;
  storage_error: boolean;
  current: Run | null;
};

export function isRetainedRun(receipt: Receipt, workspace: Pick<Workspace, "session_id" | "current">) {
  return workspace.session_id === receipt.session_id && workspace.current?.run_id === receipt.run_id;
}

export class ClientApiError extends Error {
  readonly status: number;
  readonly code?: string;
  readonly field?: string;

  constructor(message: string, status: number, code?: string, field?: string) {
    super(message);
    this.status = status;
    this.code = code;
    this.field = field;
  }
}

type RequestApi = <T>(path: string, method?: string, body?: unknown) => Promise<T>;

export const requestApi: RequestApi = async (path, method = "GET", body) => {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 10000);
  try {
    const response = await fetch(path, {
      method, signal: controller.signal, cache: "no-store",
      headers: body === undefined ? {} : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const value = response.status === 204 ? undefined : await response.json();
    if (!response.ok) {
      throw new ClientApiError(value?.error?.message ?? `请求失败（HTTP ${response.status}）`,
        response.status, value?.error?.code, value?.error?.field);
    }
    return value;
  } finally {
    clearTimeout(timer);
  }
};

export function requestId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  const chunks = [...bytes].map(byte => byte.toString(16).padStart(2, "0"));
  return [[0, 4], [4, 6], [6, 8], [8, 10], [10, 16]].map(([a, b]) => chunks.slice(a, b).join("")).join("-");
}

export function submitOrRecover(
  form: RequestForm, session_id: string, request_id: string, api: RequestApi = requestApi,
): Promise<Receipt> {
  return submitClientRequest(clientEndpoint, { session_id, request_id, form }, api);
}

export async function submitClientRequest<T extends { session_id: string; request_id: string }>(
  endpoint: string, submission: T, api: RequestApi = requestApi,
): Promise<Receipt> {
  const { session_id, request_id } = submission;
  const matches = (receipt: Receipt) =>
    receipt.request_id === request_id && receipt.session_id === session_id && Boolean(receipt.run_id);
  try {
    const receipt = await api<Receipt>(endpoint + "/runs", "POST", submission);
    if (matches(receipt)) return receipt;
  } catch (error) {
    if (error instanceof ClientApiError && (error.status < 500 ||
        error.code === "save_failed" || error.code === "transport_unavailable")) throw error;
  }
  try {
    const receipt = await api<Receipt>(endpoint + "/submissions/" + encodeURIComponent(request_id));
    if (matches(receipt)) return receipt;
  } catch {
    // The original POST may have already reached the manager.
  }
  throw new Error(`受理结果不确定。提交 ID：${request_id}`);
}

const protectedNames = new Set(["authorization", "proxy-authorization", "cookie", "set-cookie"]);
export function clearCredentials(form: RequestForm): RequestForm {
  return { ...form, headers: form.headers.map(header =>
    protectedNames.has(header.name.toLowerCase()) ? { ...header, value: "" } : header) };
}

export function validateForm(form: RequestForm, limits: Limits, session_id: string, request_id: string) {
  const length = (text: string) => new TextEncoder().encode(text).length;
  if (!limits.methods.includes(form.method)) return "请选择支持的 HTTP 方法。";
  const authority = /^https?:\/\/([^/?#]+)/i.exec(form.url)?.[1];
  if (!authority || authority.includes("@") || /[\x00-\x20\x7f\\#]/.test(form.url) ||
      form.url !== form.url.trim() || length(form.url) > limits.url_bytes)
    return "请输入完整的 HTTP/HTTPS URL。凭据请填写在请求头。";
  try {
    const url = new URL(form.url);
    if (!url.hostname) return "请输入有效的 HTTP/HTTPS URL。";
  } catch {
    return "请输入有效的 HTTP/HTTPS URL。";
  }
  if (length(form.body) > limits.body_bytes) return "请求正文超过大小上限。";
  if (form.headers.length > limits.header_count ||
      form.headers.reduce((size, header) => size + length(header.name) + length(header.value), 0) > limits.header_bytes)
    return "请求头超过数量或大小上限。";
  if (!Number.isInteger(form.timeout_ms) || form.timeout_ms < 1 || form.timeout_ms > limits.max_timeout_ms)
    return `超时请输入 1 至 ${limits.max_timeout_ms} 毫秒。`;
  if (!Number.isInteger(form.count) || form.count < 1 || form.count > limits.max_count)
    return `次数请输入 1 至 ${limits.max_count}。`;
  if (!Number.isInteger(form.interval_ms) || form.interval_ms < 0 || form.interval_ms > limits.max_interval_ms)
    return `间隔请输入 0 至 ${limits.max_interval_ms} 毫秒。`;
  if (length(JSON.stringify({ form, session_id, request_id })) > limits.submission_bytes)
    return "请求 JSON 超过大小上限。";
  return "";
}
