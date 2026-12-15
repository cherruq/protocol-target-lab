export type Pending = { kind: string; previous?: string; session: string };
export type Result = {
  kind: string;
  operation_id: string;
  success: boolean;
  error?: string;
};
export type Feedback = { kind: "success" | "error"; message: string };
export function lifecycleOutcome(
  pending: Pending,
  result: Result | null,
  session: string,
): Feedback | null {
  const unknown: Feedback = {
    kind: "error",
    message: "管理服务已重启或结果已被替换，操作结果未确认。",
  };
  if (session !== pending.session) return unknown;
  if (!result || result.operation_id === pending.previous) return null;
  if (!result.operation_id || result.kind !== pending.kind) return unknown;
  return result.success === true
    ? { kind: "success", message: "操作已完成。" }
    : { kind: "error", message: result.error ?? "操作失败。" };
}
