import { isMplsConfig, type MplsConfig } from "./mpls-config.ts";

export type MplsCheck = {
  name: string;
  passed: boolean;
  classification?: "passed" | "failed" | "environment_limited";
  environment_unavailable?: boolean;
  verification_layer?: "ethernet_receive" | "tx_boundary";
  error?: string;
  seconds?: number;
  request?: Record<string, unknown>;
  response?: Record<string, unknown>;
};

export type MplsTestReportData = {
  passed: boolean;
  protocol?: string;
  scenario?: string;
  verification_schema?: number;
  verification_layer?: "ethernet_receive" | "tx_boundary";
  outcome?: "passed" | "failed" | "environment_limited";
  checks: MplsCheck[];
  seconds?: number;
  error?: string;
  source_verification_error?: string;
  exit_code?: number | null;
  scope?: string;
  summary?: {
    total?: number;
    passed?: number;
    failed?: number;
    environment_limited?: number;
    actual_requests?: number;
    actual_responses?: number;
    unexpected_responses?: number;
  };
};

export type MplsTestRun = {
  id: string;
  instance_id: string;
  method: string;
  path: string;
  status: "running" | "passed" | "failed" | "error" | "interrupted";
  started_at: number;
  finished_at: number | null;
  source_container_id: string;
  container_name: string;
  applied_config: MplsConfig;
  report: MplsTestReportData | null;
  error: string | null;
  cleanup_complete: boolean;
};

/** Additional MPLS-only result sanity: zero exit or an empty report never establishes protocol success. */
export function mplsResultProblem(run: MplsTestRun): string | null {
  if (run.status !== "passed") return null;
  if (!isMplsConfig(run.applied_config)) {
    return "MPLS 配置快照不匹配，不能确认通过，请核对管理服务版本。";
  }
  const expected =
    run.method === "TX_BOUNDARY"
      ? 6
      : run.method === "ALL"
        ? 8
        : ["ECHO", "TC_TTL", "PADDING", "INVALID_REQUEST"].includes(run.method)
          ? 2
          : 0;
  const r = run.report;
  const expectedResponses =
    run.method === "TX_BOUNDARY" ||
    run.method === "INVALID_REQUEST" ||
    run.applied_config.scenario.mode === "silent"
      ? 0
      : run.method === "ALL"
        ? 6
        : 2;
  if (
    !expected ||
    run.path !== "echo" ||
    !r ||
    r.passed !== true ||
    !Array.isArray(r.checks) ||
    r.checks.length !== expected ||
    r.checks.some((c) => c.passed !== true) ||
    r.summary?.actual_requests !==
      (run.method === "TX_BOUNDARY" ? 18 : expected) ||
    r.summary?.actual_responses !== expectedResponses ||
    (r.summary?.unexpected_responses !== undefined &&
      r.summary.unexpected_responses !== 0) ||
    run.error ||
    r.error ||
    (r.exit_code !== undefined && r.exit_code !== 0)
  ) {
    return "MPLS 结果不完整或互相矛盾，不能确认通过：ALL 须 8 项、单案例须 2 项、TX_BOUNDARY 须 6 项实际检查，实际请求/响应数须与该快照场景一致。";
  }
  if (
    run.method === "TX_BOUNDARY" &&
    (run.applied_config.scenario.mode !== "short-ethernet" ||
      r.verification_schema !== 2 ||
      r.verification_layer !== "tx_boundary" ||
      r.outcome !== "passed" ||
      r.checks.some((c) => {
        const response = c.response;
        const b = response?.boundary_evidence as
          | Record<string, unknown>
          | undefined;
        const controls = response?.controls;
        return (
          !b ||
          b.errno !== 22 ||
          b.submitted !== false ||
          b.wire_receive_verified !== false ||
          b.source_identity_unchanged !== true ||
          b.actual_peer_responses !== 0 ||
          !Array.isArray(controls) ||
          controls.length !== 2 ||
          controls.some(
            (ctrl) =>
              !ctrl ||
              typeof ctrl !== "object" ||
              (ctrl as Record<string, unknown>).passed !== true,
          )
        );
      }))
  ) {
    return "发送边界证据、前后控制或实际请求计数不完整，不能确认通过。";
  }
  return null;
}

export function mplsResultOutcome(
  run: MplsTestRun,
): "environment_limited" | null {
  const r = run.report;
  if (
    run.status !== "failed" ||
    run.error ||
    !run.cleanup_complete ||
    !r ||
    r.error ||
    r.verification_schema !== 2 ||
    r.verification_layer !== "ethernet_receive" ||
    r.outcome !== "environment_limited" ||
    r.passed !== false ||
    r.exit_code !== 1 ||
    !isMplsConfig(run.applied_config) ||
    run.applied_config.scenario.mode !== "short-ethernet" ||
    !["ALL", "ECHO", "TC_TTL", "PADDING"].includes(run.method)
  ) {
    return null;
  }
  const expected = run.method === "ALL" ? 8 : 2;
  const limited = r.checks.filter(
    (c) => c.classification === "environment_limited" && !c.passed,
  ).length;
  return r.checks.length === expected &&
    limited === (run.method === "ALL" ? 6 : 2) &&
    r.checks.every((c) =>
      c.passed
        ? c.classification === "passed"
        : c.classification === "environment_limited",
    ) &&
    r.summary?.failed === 0 &&
    r.summary?.environment_limited === limited
    ? "environment_limited"
    : null;
}

/** Worker actual count; absence is not silently interpreted as zero. */
export function mplsUnexpectedCount(summary: unknown): number | null {
  if (!summary || typeof summary !== "object" || Array.isArray(summary)) {
    return null;
  }
  const value = (summary as Record<string, unknown>).unexpected_responses;
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0
    ? value
    : null;
}

export function mplsUnexpectedPeer(response: unknown): {
  frames: unknown[];
  total: number | null;
  serverTruncated: boolean | null;
  displayTruncated: boolean;
} | null {
  if (!response || typeof response !== "object" || Array.isArray(response)) {
    return null;
  }
  const r = response as Record<string, unknown>;
  if (!Array.isArray(r.unexpected_peer)) return null;
  const n = r.unexpected_peer_total;
  return {
    frames: r.unexpected_peer.slice(0, 8),
    total:
      typeof n === "number" && Number.isSafeInteger(n) && n >= 0 ? n : null,
    serverTruncated:
      typeof r.unexpected_peer_truncated === "boolean"
        ? r.unexpected_peer_truncated
        : null,
    displayTruncated: r.unexpected_peer.length > 8,
  };
}
