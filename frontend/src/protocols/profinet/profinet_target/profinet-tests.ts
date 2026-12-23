import { isProfinetConfig, type ProfinetConfig } from "./profinet-config.ts";

export type ProfinetTestCheck = {
  name: string;
  passed: boolean;
  seconds?: number;
  error?: string;
  request?: Record<string, unknown>;
  response?: Record<string, unknown>;
};

export type ProfinetTestReportData = {
  passed: boolean;
  seconds?: number;
  exit_code?: number | null;
  error?: string;
  contract_error?: string;
  source_verification_error?: string;
  restoration_complete?: boolean;
  restoration?: unknown;
  checks?: ProfinetTestCheck[];
  summary?: Record<string, unknown>;
};

export type ProfinetTestRun = {
  id: string;
  instance_id: string;
  method: string;
  path: string;
  status: "running" | "passed" | "failed" | "error" | "interrupted";
  started_at: number;
  finished_at: number | null;
  source_container_id: string;
  container_name: string;
  applied_config: ProfinetConfig;
  report: ProfinetTestReportData | null;
  error: string | null;
  cleanup_complete: boolean;
};

export const profinetMethodChecks: Record<string, number> = {
  DCP_READ: 14,
  PTCP_N_DELAY: 2,
  PTCP_F_DELAY: 2,
  PTCP_SYNC: 2,
  PTCP_SYNC_FOLLOW_UP: 2,
  PTCP_ANNOUNCE: 2,
  ALL: 24,
  DCP_WRITE_STATION_TEMP: 1,
  DCP_WRITE_IP_TEMP: 1,
  DCP_SIGNAL: 2,
};

export const profinetMethodRequests: Record<string, number> = {
  DCP_READ: 14,
  PTCP_N_DELAY: 2,
  PTCP_F_DELAY: 2,
  PTCP_SYNC: 2,
  PTCP_SYNC_FOLLOW_UP: 4,
  PTCP_ANNOUNCE: 2,
  ALL: 26,
  DCP_SIGNAL: 2,
};

export function profinetWriteMethod(method: string) {
  return method === "DCP_WRITE_STATION_TEMP" || method === "DCP_WRITE_IP_TEMP";
}

export function profinetActualCount(
  summary: unknown,
  key: string,
): number | null {
  if (!summary || typeof summary !== "object" || Array.isArray(summary)) {
    return null;
  }
  const n = (summary as Record<string, unknown>)[key];
  return typeof n === "number" && Number.isSafeInteger(n) && n >= 0 ? n : null;
}

export function profinetResultProblem(run: ProfinetTestRun): string | null {
  if (run.status !== "passed") return null;
  const r = run.report;
  const n = profinetMethodChecks[run.method];
  if (
    !isProfinetConfig(run.applied_config) ||
    run.path !== "suite" ||
    !n ||
    !r ||
    r.passed !== true ||
    !Array.isArray(r.checks) ||
    r.checks.length !== n ||
    r.checks.some((c) => c.passed !== true) ||
    run.error ||
    r.error ||
    r.contract_error ||
    (r.exit_code !== undefined && r.exit_code !== 0)
  ) {
    return "通过报告缺少完整逐项检查、存在错误或客户端退出码非零。";
  }
  if (
    profinetActualCount(r.summary, "total") !== n ||
    profinetActualCount(r.summary, "passed") !== n ||
    profinetActualCount(r.summary, "failed") !== 0
  ) {
    return "通过报告的摘要计数与逐项检查数不一致。";
  }
  const keys = [
    "actual_requests",
    "actual_responses",
    "matched_responses",
    "other_node_responses",
    "unexpected_responses",
  ];
  const counts = keys.map((k) => profinetActualCount(r.summary, k));
  if (counts.some((v) => v === null)) {
    return "通过报告缺少实际发送或接收报文计数。";
  }
  const [req, rx, matched, other, unexpected] = counts as number[];
  if (
    req === 0 ||
    (profinetMethodRequests[run.method] !== undefined &&
      req !== profinetMethodRequests[run.method]) ||
    unexpected !== 0 ||
    rx !== matched + other + unexpected
  ) {
    return "通过报告的实际请求数、回复归因或意外帧数不自洽。";
  }
  if (
    ["PTCP_SYNC", "PTCP_SYNC_FOLLOW_UP", "PTCP_ANNOUNCE"].includes(
      run.method,
    ) &&
    rx !== 0
  ) {
    return "Sync/Announce 不应产生协议线 ACK 实收回复。";
  }
  if (profinetWriteMethod(run.method) && r.restoration_complete !== true) {
    return "临时写入验证未确认恢复完成，不能视为通过。";
  }
  return null;
}
