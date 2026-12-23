export type RoleReply<T> =
  | { kind: "result"; data: T }
  | { kind: "accepted"; data: T }
  | {
      kind: "rejected";
      data: { code?: string; field?: string; message: string };
    }
  | {
      kind: "error";
      category: string;
      code: string;
      message: string;
    };

export class RoleApiError extends Error {
  readonly category?: string;
  readonly status: number;
  readonly code?: string;
  readonly field?: string;

  constructor(
    message: string,
    status: number,
    code?: string,
    field?: string,
    category?: string,
  ) {
    super(message);
    this.status = status;
    this.category = category;
    this.code = code;
    this.field = field;
  }
}

export async function apiRequest<T>(
  path: string,
  method = "GET",
  body?: unknown,
): Promise<T> {
  const controller = new AbortController();
  const timer = globalThis.setTimeout(() => controller.abort(), 10000);
  try {
    const response = await fetch(path, {
      method,
      signal: controller.signal,
      cache: "no-store",
      redirect: "error",
      headers: body === undefined ? {} : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const value = response.status === 204 ? undefined : await response.json();
    if (method === "POST" && (!response.ok || value?.kind === "error")) {
      if (
        value?.kind !== "error" ||
        !["before_dispatch", "invocation"].includes(value.category) ||
        typeof value.code !== "string" ||
        typeof value.message !== "string"
      ) {
        throw new RoleApiError(
          "响应无效，调用结果未确认。",
          response.status,
          "invalid_reply",
          undefined,
          "invocation",
        );
      }
    }
    if (!response.ok) {
      throw new RoleApiError(
        value?.error?.message ??
          value?.message ??
          `请求失败（HTTP ${response.status}）`,
        response.status,
        value?.error?.code ?? value?.code,
        value?.error?.field ?? value?.field,
        value?.category,
      );
    }
    return value as T;
  } catch (error) {
    if (controller.signal.aborted) {
      throw new RoleApiError(
        "等待响应超时。",
        0,
        "timeout",
        undefined,
        "invocation",
      );
    }
    if (error instanceof RoleApiError) throw error;
    throw new RoleApiError(
      "连接中断或响应无效，调用结果未确认。",
      0,
      "transport",
      undefined,
      "invocation",
    );
  } finally {
    globalThis.clearTimeout(timer);
  }
}

async function call<T>(
  expected: "result" | "accepted",
  role: string,
  operation: string,
  input: unknown = null,
): Promise<T> {
  const reply = await apiRequest<RoleReply<T>>(
    `/api/roles/${encodeURIComponent(role)}/invoke`,
    "POST",
    { operation, input },
  );
  if (reply?.kind === expected && "data" in reply) return reply.data;
  if (reply?.kind === "error")
    throw new RoleApiError(
      reply.message,
      500,
      reply.code,
      undefined,
      reply.category,
    );
  if (reply?.kind === "rejected" && reply.data?.message) {
    throw new RoleApiError(
      reply.data.message,
      422,
      reply.data.code,
      reply.data.field,
    );
  }
  throw new RoleApiError(
    "响应类型无效，调用结果未确认。",
    500,
    "invalid_reply",
    undefined,
    "invocation",
  );
}
export function invokeRole<T>(
  role: string,
  operation: string,
  input: unknown = null,
) {
  return call<T>("result", role, operation, input);
}
export function submitRole<T>(
  role: string,
  operation: string,
  input: unknown = null,
) {
  return call<T>("accepted", role, operation, input);
}
