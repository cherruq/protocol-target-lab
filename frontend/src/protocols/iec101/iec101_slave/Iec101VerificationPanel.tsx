import { useEffect, useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import useProtocolTests from "../../../shared/useProtocolTests";
import {
  iec101CaseLabels,
  iec101Description,
  iec101PathLabels,
  sameIec101Config,
  type Iec101Config,
} from "./iec101-config.ts";

type Check = {
  name: string;
  passed: boolean;
  error?: string;
  seconds?: number;
  request?: Record<string, unknown>;
  response?: Record<string, unknown>;
};

type TestRun = {
  id: string;
  instance_id: string;
  method: string;
  path: string;
  status: "running" | "passed" | "failed" | "error" | "interrupted";
  started_at: number;
  finished_at: number | null;
  source_container_id: string;
  container_name: string;
  applied_config: Iec101Config;
  report: {
    passed: boolean;
    checks: Check[];
    seconds?: number;
    error?: string;
    exit_code?: number | null;
    summary?: { total?: number; passed?: number; failed?: number };
  } | null;
  error: string | null;
  cleanup_complete: boolean;
};

type TestSnapshot = {
  session_id: string;
  cases: string[];
  paths: string[];
  case_labels?: Record<string, string>;
  path_label?: string;
  current: TestRun | null;
};

type Target = {
  id: string;
  status: string;
  enabled: boolean;
  current_operation: unknown;
  container_id: string | null;
  applied_config: Iec101Config | null;
};

const statuses: Record<TestRun["status"], string> = {
  running: "测试运行中",
  passed: "测试通过",
  failed: "测试失败",
  error: "环境错误",
  interrupted: "测试已中断",
};

function boundedPreview(value: unknown, limit = 16384) {
  const text = JSON.stringify(value, null, 2) || "";
  return {
    text: text.slice(0, limit),
    truncated: text.length > limit,
    originalCharacters: text.length,
  };
}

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
          <pre className="iec101-wire">{preview.text}</pre>
          {preview.truncated && (
            <p>
              页面预览已截断（原字符数 {preview.originalCharacters.toLocaleString()}
              ），可下载 JSON 查看保留记录。
            </p>
          )}
        </>
      ) : (
        <p className="muted">本项未提供此方向的收发摘要。</p>
      )}
    </div>
  );
}

export default function Iec101VerificationPanel({
  instance,
  hasUnappliedConfig,
  operationsLocked,
}: {
  instance: Target;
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
  } = useProtocolTests<TestSnapshot>(instance.id, "iec101_slave");

  const paths = snapshot?.paths ?? ["dual", "single", "double"];
  const [selectedPath, setSelectedPath] = useState("dual");

  useEffect(() => {
    if (paths.length > 0 && !paths.includes(selectedPath)) {
      setSelectedPath(paths[0]);
    }
  }, [paths.join(","), selectedPath]);

  const current = snapshot?.current ?? null;
  const running = snapshot?.current?.status === "running";
  const cases = snapshot?.cases ?? [];
  const disabled =
    operationsLocked ||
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
        !sameIec101Config(current.applied_config, instance.applied_config)),
  );

  const labelFor = (method: string) =>
    snapshot?.case_labels?.[method] || iec101CaseLabels[method] || method;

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
      className="panel iec101-tests"
      aria-labelledby={`iec101-tests-${instance.id}`}
    >
      <div className="panel-heading">
        <h2 id={`iec101-tests-${instance.id}`}>内置客户端测试</h2>
        <span className="muted">
          {snapshot?.path_label || "通道"}：<code>{selectedPath}</code>
        </span>
      </div>
      <div className="iec101-tests-body">
        <p className="field-help">{guideText("iec101.verification.scope")}</p>
        {hasUnappliedConfig && (
          <div className="test-config-notice">
            存在未应用的配置修改；内置测试使用当前生效双通道快照，不会自动保存或重启服务。
          </div>
        )}
        <div className="iec101-path-bar">
          <label htmlFor={`iec101-path-${instance.id}`}>
            验证通道范围
            <select
              id={`iec101-path-${instance.id}`}
              value={selectedPath}
              onChange={(e) => setSelectedPath(e.target.value)}
              disabled={disabled}
            >
              {paths.map((option) => (
                <option key={option} value={option}>
                  {iec101PathLabels[option] || option}
                </option>
              ))}
            </select>
          </label>
        </div>
        <div className="iec101-case-buttons">
          {cases.map((method) => (
            <button
              type="button"
              key={method}
              className={`button ${method === "ALL" ? "primary" : ""}`}
              disabled={disabled}
              onClick={() => void start({ method, path: selectedPath })}
            >
              {labelFor(method)}
            </button>
          ))}
        </div>
        {!instance.enabled || instance.status !== "running" ? (
          <p className="field-help">
            启动 IEC 101 Slave 并确认双通道运行就绪后，可发起客户端测试。
          </p>
        ) : instance.current_operation ? (
          <p className="field-help">协议操作进行中，完成后可发起客户端测试。</p>
        ) : null}
        {fetchError && (
          <div className="test-error" role="alert">
            无法读取测试状态：{fetchError}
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
            正在提交客户端测试…
          </p>
        )}
        {current ? (
          <div className="test-result" aria-live="polite">
            <div className="test-result-heading">
              <div>
                <span className={`test-status test-status-${current.status}`}>
                  {statuses[current.status]}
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
              <span>测试快照：{iec101Description(current.applied_config)}</span>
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
                ? "客户端容器已清理"
                : current.status === "running"
                  ? "客户端容器运行中，尚未清理"
                  : `客户端容器未清理，存在残留：${current.container_name}`}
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
            {checks.length > 0 ? (
              <>
                <p className="iec101-test-counts">
                  共 {checks.length} 项 · 通过 {passedCount} · 失败 {failedCount}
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
                          title="IEC 101 请求与 FT1.2 帧"
                          message={check.request}
                        />
                        <WireCard
                          title="IEC 101 响应与 ASDU 解析"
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
                  ? "正在执行 IEC 101 独立 FT1.2 主站协议验证，结果将自动刷新。"
                  : "没有可展示的逐项结果，请查看本次测试状态与错误原因。"}
              </p>
            )}
          </div>
        ) : !submitting && !fetchError ? (
          <p className="field-help">
            尚无客户端测试结果。仅保留当前或最后一次测试，不保存历史记录。
          </p>
        ) : null}
      </div>
    </section>
  );
}
