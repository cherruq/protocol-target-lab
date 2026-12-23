import { guideText } from "../../../framework/protocol-description.ts";
import useProtocolTests from "../../../shared/useProtocolTests";
import MplsTestReport from "./MplsTestReport";
import {
  boundedPreview,
  mplsCaseLabels,
  mplsDescription,
  mplsReportLabel,
  sameMplsConfig,
  type MplsConfig,
} from "./mpls-config.ts";
import {
  mplsResultOutcome,
  mplsResultProblem,
  type MplsTestRun,
} from "./mpls-tests.ts";

type TestSnapshot = {
  session_id: string;
  cases: string[];
  paths: string[];
  case_labels?: Record<string, string>;
  path_label?: string;
  current: MplsTestRun | null;
};

type Target = {
  id: string;
  status: string;
  enabled: boolean;
  current_operation: unknown;
  container_id: string | null;
  applied_config: MplsConfig | null;
};

const STATUSES: Record<MplsTestRun["status"], string> = {
  running: "测试运行中",
  passed: "测试通过",
  failed: "测试失败",
  error: "环境错误",
  interrupted: "测试已中断",
};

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
          <pre className="mpls-wire">{preview.text}</pre>
          {preview.truncated && (
            <p className="field-help">
              页面预览已截断（原字符数 {preview.originalCharacters.toLocaleString()}），可下载 JSON 查看完整报告。
            </p>
          )}
        </>
      ) : (
        <p className="muted">本项未提供此方向摘要。</p>
      )}
    </div>
  );
}

export default function MplsVerificationPanel({
  instance,
  ready,
  hasUnappliedConfig,
  operationsLocked,
}: {
  instance: Target;
  ready: boolean;
  hasUnappliedConfig: boolean;
  operationsLocked: boolean;
}) {
  const {
    snapshot,
    fetchError,
    startError,
    notice,
    submitting,
    start,
  } = useProtocolTests<TestSnapshot>(instance.id, "mpls_icmp_echo_responder");

  const current = snapshot?.current ?? null;
  const running = current?.status === "running";
  const path = snapshot?.paths[0] ?? "echo";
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
  const limitedCount = checks.filter(
    (item) => !item.passed && item.classification === "environment_limited",
  ).length;
  const failedCount = checks.length - passedCount - limitedCount;
  const sanityProblem = current ? mplsResultProblem(current) : null;
  const limitedOutcome = current ? mplsResultOutcome(current) : null;
  const sourceChanged = Boolean(
    current &&
      (instance.status !== "running" ||
        current.source_container_id !== instance.container_id ||
        !instance.applied_config ||
        !sameMplsConfig(current.applied_config, instance.applied_config)),
  );

  const labelFor = (method: string) =>
    snapshot?.case_labels?.[method] || mplsCaseLabels[method] || method;

  function download() {
    if (!current) return;
    const url = URL.createObjectURL(
      new Blob([JSON.stringify(current, null, 2) + "\n"], {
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

  return (
    <section
      className="panel"
      aria-labelledby={`mpls-tests-${instance.id}`}
    >
      <div className="panel-heading">
        <h2 id={`mpls-tests-${instance.id}`}>
          内置二层客户端验证（同镜像 0x8847 请求 / 0x0800 实收）
        </h2>
        <span className="muted">
          {snapshot?.path_label || "单标签 Echo"}：<code>{path}</code>
        </span>
      </div>
      <div className="mpls-tests-body">
        <p className="field-help">{guideText("mpls.verification.scope")}</p>
        {instance.applied_config && (
          <div className="test-snapshot">
            <strong>当前生效配置</strong>
            <span>{mplsDescription(instance.applied_config)}</span>
          </div>
        )}
        {hasUnappliedConfig && (
          <div className="test-config-notice">
            存在未应用的配置修改；内置验证针对当前生效配置快照，不会自动保存或重启服务。
          </div>
        )}
        <div className="mpls-case-buttons">
          {cases.map((method) => (
            <button
              type="button"
              key={method}
              className={`button ${method === "ALL" ? "primary" : ""}`}
              disabled={disabled}
              onClick={() => void start({ method, path })}
            >
              {labelFor(method)}
            </button>
          ))}
        </div>
        {!instance.enabled || instance.status !== "running" ? (
          <p className="field-help">
            启动 MPLS ICMP Echo Responder 并确认运行态就绪后，可发起内置二层验证。
          </p>
        ) : instance.current_operation ? (
          <p className="field-help">协议操作进行中，完成后可发起验证。</p>
        ) : !ready ? (
          <p className="field-help">
            等待私有观察器、AF_PACKET 套接字、cBPF 过滤器与主循环心跳就绪。
          </p>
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
            正在提交 MPLS 内置二层验证…
          </p>
        )}

        {current ? (
          <div className="test-result" aria-live="polite">
            <div className="test-result-heading">
              <div>
                <span
                  className={`test-status ${
                    limitedOutcome === "environment_limited"
                      ? "mpls-status-limited"
                      : sanityProblem
                        ? "test-status-error"
                        : `test-status-${current.status}`
                  }`}
                >
                  {limitedOutcome === "environment_limited"
                    ? "环境受限（内核拒绝 13 字节短帧）"
                    : sanityProblem
                      ? "结果待核对"
                      : STATUSES[current.status]}
                </span>
                <strong>
                  {mplsReportLabel(current.method, current.applied_config)} ·{" "}
                  {current.path}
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
              <span>测试快照：{mplsDescription(current.applied_config)}</span>
              <span>
                被测容器：<code>{current.source_container_id.slice(0, 12)}</code>
              </span>
              {current.report?.exit_code !== undefined && (
                <span>
                  客户端退出码：
                  {current.report.exit_code === null
                    ? "未取得"
                    : current.report.exit_code}
                </span>
              )}
            </div>
            {sourceChanged && (
              <p className="test-config-notice">
                此结果来自先前的被测容器或配置快照，不代表当前服务的新状态。
              </p>
            )}
            <div
              className={`test-cleanup ${current.cleanup_complete ? "complete" : current.status === "running" ? "pending" : "residue"}`}
            >
              {current.cleanup_complete
                ? "一次性对端容器已清理"
                : current.status === "running"
                  ? "一次性对端容器运行中，尚未清理"
                  : `对端容器未确认清理，存在残留：${current.container_name}`}
            </div>

            {sanityProblem && (
              <div className="test-error" role="alert">
                {sanityProblem}
              </div>
            )}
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
            {current.report?.source_verification_error && (
              <div className="test-error" role="alert">
                目标身份与链路核验：{current.report.source_verification_error}
              </div>
            )}

            <MplsTestReport run={current} />

            {checks.length > 0 ? (
              <>
                <p className="mpls-test-counts">
                  共 {checks.length} 项检查 · 通过 {passedCount} · 失败{" "}
                  {failedCount}
                  {limitedCount > 0 ? ` · 环境受限 ${limitedCount}` : ""}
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
                          {check.passed
                            ? "通过"
                            : check.classification === "environment_limited"
                              ? "环境受限"
                              : "失败"}
                        </span>
                      </summary>
                      {check.error && (
                        <p className="test-check-error">{check.error}</p>
                      )}
                      <div className="test-wire-grid">
                        <WireCard
                          title="发送的实际 MPLS 请求帧"
                          message={check.request}
                        />
                        <WireCard
                          title="实际接收回复 / 边界与事件证据"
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
                  ? "同镜像二层客户端执行中，结果将自动刷新。"
                  : "没有可展示的逐项结果，请查看上方状态与错误原因。"}
              </p>
            )}
          </div>
        ) : !submitting && !fetchError ? (
          <p className="field-help">
            尚无内置二层验证结果。仅保留当前或最后一次验证，不保存历史记录。
          </p>
        ) : null}
      </div>
    </section>
  );
}
