import { guideText } from "../../../framework/protocol-description.ts";
import useProtocolTests from "../../../shared/useProtocolTests";
import {
  boundedPreview,
  redactRipConfigForExport,
  ripCaseLabels,
  ripDescription,
  sameRipConfig,
  type RipConfig,
  type RipSpec,
} from "./rip-config.ts";

type RipCheck = {
  name: string;
  passed: boolean;
  seconds?: number;
  error?: string;
  request?: Record<string, unknown>;
  response?: Record<string, unknown>;
};

type RipTestRun = {
  id: string;
  instance_id: string;
  status: "running" | "passed" | "failed" | "error" | "interrupted";
  method: string;
  path: string;
  source_container_id: string;
  container_name: string;
  cleanup_complete: boolean;
  applied_config: RipConfig;
  error: string | null;
  report: {
    protocol?: string;
    rip_version?: number;
    passed?: boolean;
    seconds?: number;
    exit_code?: number | null;
    error?: string | null;
    contract_error?: string | null;
    source_verification_error?: string | null;
    checks?: RipCheck[];
    summary?: {
      total?: number;
      passed?: number;
      failed?: number;
      tx_packets?: number;
      rx_packets?: number;
    };
  } | null;
};

type TestSnapshot = {
  session_id: string;
  cases: string[];
  paths: string[];
  case_labels?: Record<string, string>;
  path_label?: string;
  current: RipTestRun | null;
};

type Target = {
  id: string;
  status: string;
  enabled: boolean;
  current_operation: unknown;
  container_id: string | null;
  applied_config: RipConfig | null;
};

const STATUSES: Record<RipTestRun["status"], string> = {
  running: "测试运行中",
  passed: "测试通过",
  failed: "测试失败",
  error: "环境错误",
  interrupted: "测试已中断",
};

const SINGLE_CASES = [
  "REQUEST_TABLE",
  "ROUTE_LEARN_WITHDRAW",
  "VERSION_AND_MALFORMED",
  "AUTH_REJECT",
];

function WireCard({
  title,
  message,
}: {
  title: string;
  message?: Record<string, unknown>;
}) {
  const preview = message ? boundedPreview(message) : null;
  return (
    <div className="wire-summary">
      <h4>{title}</h4>
      {preview ? (
        <>
          <pre className="rip-wire">{preview.text}</pre>
          {preview.truncated && (
            <p className="field-help">
              页面预览已截断（原字符数{" "}
              {preview.originalCharacters.toLocaleString()}），可下载 JSON
              查看完整报告。
            </p>
          )}
        </>
      ) : (
        <p className="muted">本项未提供此方向摘要。</p>
      )}
    </div>
  );
}

export default function RipVerificationPanel({
  spec,
  instance,
  ready,
  hasUnappliedConfig,
  operationsLocked,
}: {
  spec: RipSpec;
  instance: Target;
  ready: boolean;
  hasUnappliedConfig: boolean;
  operationsLocked: boolean;
}) {
  const { snapshot, fetchError, startError, notice, submitting, start } =
    useProtocolTests<TestSnapshot>(instance.id, spec.roleId);

  const current = snapshot?.current ?? null;
  const running = current?.status === "running";
  const path = snapshot?.paths[0] ?? spec.path;
  const cases = snapshot?.cases ?? [];
  const disabled =
    operationsLocked ||
    !ready ||
    !snapshot ||
    !cases.length ||
    Boolean(fetchError) ||
    submitting ||
    running ||
    instance.status !== "running" ||
    !instance.enabled ||
    Boolean(instance.current_operation) ||
    !instance.applied_config;

  const checks = current?.report?.checks ?? [];
  const passedCount = checks.filter((item) => item.passed).length;
  const failedCount = checks.length - passedCount;
  const sourceChanged = Boolean(
    current &&
      (instance.status !== "running" ||
        current.source_container_id !== instance.container_id ||
        !instance.applied_config ||
        !sameRipConfig(spec, current.applied_config, instance.applied_config)),
  );

  const labelFor = (method: string) =>
    snapshot?.case_labels?.[method] || ripCaseLabels[method] || method;

  function download() {
    if (!current) return;
    const redacted: RipTestRun = {
      ...current,
      applied_config: redactRipConfigForExport(current.applied_config),
    };
    const url = URL.createObjectURL(
      new Blob([JSON.stringify(redacted, null, 2) + "\n"], {
        type: "application/json;charset=utf-8",
      }),
    );
    const link = document.createElement("a");
    link.href = url;
    link.download = `${instance.id}-test-${current.id}.json`;
    document.body.append(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  const singleCases = SINGLE_CASES.filter((m) => cases.includes(m));
  const authPlaintextActive =
    spec.supportsAuth && instance.applied_config?.auth_mode === "plaintext";

  return (
    <section className="panel" aria-labelledby={`rip-tests-${instance.id}`}>
      <div className="panel-heading">
        <h2 id={`rip-tests-${instance.id}`}>
          内置验证对端（{spec.rfcLabel}）
        </h2>
        <span className="muted">
          {snapshot?.path_label || `${spec.rfcLabel} 验证套件`}：
          <code>{path}</code>
        </span>
      </div>
      <div className="rip-tests-body">
        <p className="field-help">{guideText(spec.verificationGuideId)}</p>
        {instance.applied_config && (
          <div className="test-snapshot">
            <strong>当前生效配置</strong>
            <span>{ripDescription(spec, instance.applied_config)}</span>
          </div>
        )}
        {hasUnappliedConfig && (
          <div className="test-config-notice">
            存在未应用的配置修改；内置验证针对当前生效配置快照，不会自动保存或重启服务。
          </div>
        )}

        {cases.includes("ALL") && (
          <div className="rip-case-group">
            <p className="rip-case-group-title">全套验证</p>
            <div className="rip-case-buttons">
              <button
                type="button"
                className="button primary"
                disabled={disabled}
                onClick={() => void start({ method: "ALL", path })}
              >
                {labelFor("ALL")}
              </button>
            </div>
          </div>
        )}

        {singleCases.length > 0 && (
          <div className="rip-case-group">
            <p className="rip-case-group-title">单项验证</p>
            <div className="rip-case-buttons">
              {singleCases.map((method) => {
                const authBlocked =
                  method === "AUTH_REJECT" && !authPlaintextActive;
                return (
                  <button
                    type="button"
                    key={method}
                    className="button"
                    disabled={disabled || authBlocked}
                    title={
                      authBlocked
                        ? "仅在生效配置 auth_mode=plaintext 时可用"
                        : undefined
                    }
                    onClick={() => void start({ method, path })}
                  >
                    {labelFor(method)}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {!instance.enabled || instance.status !== "running" ? (
          <p className="field-help">
            启动 {spec.displayName} 并确认 BIRD 运行态就绪后，可发起内置验证。
          </p>
        ) : instance.current_operation ? (
          <p className="field-help">协议操作进行中，完成后可发起验证。</p>
        ) : !ready ? (
          <p className="field-help">等待 BIRD 守护进程与私有观察器就绪。</p>
        ) : null}

        {fetchError && (
          <div className="test-error" role="alert">
            无法读取验证状态：{fetchError}
          </div>
        )}
        {startError && (
          <div className="test-error" role="alert">
            {startError}
          </div>
        )}
        {notice && (
          <div className="test-config-notice" role="status">
            {notice}
          </div>
        )}
        {submitting && !current && (
          <p className="field-help" role="status">
            正在提交 RIP 内置验证…
          </p>
        )}

        {current ? (
          <div className="test-result" aria-live="polite">
            <div className="test-result-heading">
              <div>
                <span className={`test-status test-status-${current.status}`}>
                  {STATUSES[current.status]}
                </span>
                <strong>
                  {labelFor(current.method)} · {current.path}
                </strong>
                {typeof current.report?.seconds === "number" && (
                  <span className="muted">
                    客户端耗时 {current.report.seconds.toFixed(2)} 秒
                  </span>
                )}
              </div>
              <button
                className="button"
                type="button"
                disabled={current.status === "running"}
                onClick={download}
              >
                下载 JSON 报告
              </button>
            </div>

            <div className="test-snapshot">
              <span>
                测试快照：{ripDescription(spec, current.applied_config)}
              </span>
              <span>
                被测容器：<code>{current.source_container_id.slice(0, 12)}</code>
              </span>
              {current.report?.summary && (
                <span>
                  TX {current.report.summary.tx_packets ?? 0} 包 · RX{" "}
                  {current.report.summary.rx_packets ?? 0} 包
                </span>
              )}
            </div>

            {sourceChanged && (
              <p className="test-config-notice">
                此结果来自先前的被测容器或配置快照，不代表当前服务的新状态。
              </p>
            )}

            <div
              className={`test-cleanup ${
                current.cleanup_complete
                  ? "complete"
                  : current.status === "running"
                    ? "pending"
                    : "residue"
              }`}
            >
              {current.cleanup_complete
                ? "一次性对端容器已清理"
                : current.status === "running"
                  ? "一次性对端容器运行中，尚未清理"
                  : `对端容器未确认清理，存在残留：${current.container_name}`}
            </div>

            {current.error && (
              <div className="test-error" role="alert">
                客户端执行错误：{current.error}
              </div>
            )}
            {current.report?.error && current.report.error !== current.error && (
              <div className="test-error" role="alert">
                测试报告：{current.report.error}
              </div>
            )}
            {current.report?.contract_error && (
              <div className="test-error" role="alert">
                报告契约校验：{current.report.contract_error}
              </div>
            )}
            {current.report?.source_verification_error && (
              <div className="test-error" role="alert">
                源身份与链路核验：{current.report.source_verification_error}
              </div>
            )}

            {checks.length > 0 ? (
              <>
                <p className="rip-test-counts">
                  共 {checks.length} 项检查 · 通过 {passedCount} · 失败{" "}
                  {failedCount}
                </p>
                <div className="test-check-list">
                  {checks.map((check, index) => (
                    <details
                      className={`test-check ${check.passed ? "passed" : "failed"}`}
                      key={`${current.id}-${index}`}
                      open={!check.passed}
                    >
                      <summary>
                        <span className="test-check-name">{check.name}</span>
                        {typeof check.seconds === "number" && (
                          <span className="muted">
                            {check.seconds.toFixed(3)} 秒
                          </span>
                        )}
                        <span className="test-check-outcome">
                          {check.passed ? "通过" : "失败"}
                        </span>
                      </summary>
                      {check.error && (
                        <p className="test-check-error">{check.error}</p>
                      )}
                      <div className="test-wire-grid">
                        <WireCard
                          title="验证请求 / 预期参数"
                          message={check.request}
                        />
                        <WireCard
                          title="实测响应 / BIRD 观察证据"
                          message={check.response}
                        />
                      </div>
                    </details>
                  ))}
                </div>
              </>
            ) : (
              <p className="field-help">
                {current.status === "running"
                  ? "一次性验证对端执行中，结果将自动刷新。"
                  : "没有可展示的逐项结果，请查看上方状态与错误原因。"}
              </p>
            )}
          </div>
        ) : !submitting && !fetchError ? (
          <p className="field-help">
            尚无内置验证结果。仅保留当前或最后一次验证，不保存历史记录。
          </p>
        ) : null}
      </div>
    </section>
  );
}
