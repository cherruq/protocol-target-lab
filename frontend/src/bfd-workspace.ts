import { sameBfdConfig, type BfdConfig } from "./bfd-config.ts";
import type { ProtocolTestRun } from "./protocol-tests.ts";

export type BfdWorkspaceTarget = {
  id: string;
  status: string;
  enabled: boolean;
  container_id: string | null;
  config: BfdConfig;
  applied_config: BfdConfig | null;
  error: string | null;
};

export function bfdEndpointConfig(instance: BfdWorkspaceTarget, disconnected: boolean) {
  if (disconnected) return null;
  if (instance.status === "stopped") {
    return { config: instance.config, label: "下次启动配置" };
  }
  if (instance.status === "running" && instance.applied_config) {
    return { config: instance.applied_config, label: "当前生效配置" };
  }
  return null;
}

export function bfdVerificationIsPrevious(run: ProtocolTestRun<BfdConfig>, instance: BfdWorkspaceTarget) {
  return instance.status !== "running" || run.source_container_id !== instance.container_id ||
    !instance.applied_config || !sameBfdConfig(run.applied_config, instance.applied_config);
}

const verificationLabels = {
  running: "验证中",
  passed: "验证通过",
  failed: "验证失败",
  error: "验证出错",
  interrupted: "验证已中断",
};

export function bfdVerificationSummary(run: ProtocolTestRun<BfdConfig>) {
  const checks = Array.isArray(run.report?.checks) ? run.report.checks : [];
  return {
    label: verificationLabels[run.status],
    checks,
    errors: [...new Set([run.error, run.report?.error, run.report?.source_verification_error]
      .filter((error): error is string => typeof error === "string" && error.length > 0))],
    cleanup: run.cleanup_complete ? "临时对端容器已清理" : run.status === "running"
      ? "临时对端容器待清理" : "临时对端容器清理未确认",
  };
}
