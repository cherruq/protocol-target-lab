import { guideText } from "../../../framework/protocol-description.ts";
import { useState } from "react";
import { sameGeneratedConfig, type Config } from "./config";
import useProtocolTests from "../../../shared/useProtocolTests";
import {
  resultCounts,
  testMethods,
  httpMethodsForPath,
  httpResponseStatus,
  testPaths,
  testDurationLabel,
  type TestPath,
  type TestRun,
  type TestSnapshot,
  type WireMessage,
} from "./client-tests";

type Target = {
  id: string;
  status: string;
  enabled: boolean;
  current_operation: unknown;
  container_id: string | null;
  applied_config: Config | null;
};
const statuses: Record<TestRun["status"], string> = {
  running: "测试运行中",
  passed: "测试通过",
  failed: "测试失败",
  error: "环境错误",
  interrupted: "测试已中断",
};

function configDescription(config: Config): string {
  const mode = `${config.response_length.toLocaleString()} 字节 · ${config.response_mode === "fixed" ? "固定内容" : "每次随机"}`;
  return `${config.tls_enabled ? "HTTPS" : "HTTP"} · ${config.bind_ip}:${config.port} · ${mode}`;
}

function WireSummary({
  title,
  message,
}: {
  title: string;
  message?: WireMessage;
}) {
  const bytes = message?.wire ?? message;
  return (
    <div className="wire-summary">
      <h4>{title}</h4>
      {message ? (
        <>
          <dl>
            {message.method && (
              <div>
                <dt>方法</dt>
                <dd>{message.method}</dd>
              </div>
            )}
            {message.path && (
              <div>
                <dt>路径</dt>
                <dd>{message.path}</dd>
              </div>
            )}
            {message.status !== undefined && (
              <div>
                <dt>HTTP 状态</dt>
                <dd>{httpResponseStatus(message)}</dd>
              </div>
            )}
            {bytes?.body_length !== undefined && (
              <div>
                <dt>{message.wire ? "原始报文原长度" : "正文原长度"}</dt>
                <dd>{bytes?.body_length.toLocaleString()} 字节</dd>
              </div>
            )}
            {message.tls?.version && (
              <div>
                <dt>TLS</dt>
                <dd>
                  {message.tls.version} · {message.tls.cipher}
                </dd>
              </div>
            )}
            {message.tls?.verified_server_name && (
              <div>
                <dt>已校验证书名称</dt>
                <dd>{message.tls.verified_server_name}</dd>
              </div>
            )}
          </dl>
          {message.headers && (
            <details className="wire-headers">
              <summary>
                HTTP 头
                {message.headers_truncated
                  ? ` · 摘要已截断（原长度 ${message.headers_original_length?.toLocaleString() ?? "未知"}）`
                  : message.headers_original_length !== undefined
                    ? ` · 原长度 ${message.headers_original_length.toLocaleString()}`
                    : ""}
              </summary>
              <pre>
                {Object.entries(message.headers)
                  .map(
                    ([key, value]) =>
                      `${key}: ${typeof value === "string" ? value : JSON.stringify(value)}`,
                  )
                  .join("\n") || "（无）"}
              </pre>
            </details>
          )}
          {bytes?.body_preview_hex !== undefined && (
            <div className="wire-body">
              <span>
                {message.wire ? "原始报文" : "正文"}十六进制预览
                {bytes?.body_truncated ? " · 已截断" : " · 完整"}
              </span>
              <pre>{bytes?.body_preview_hex || "（空字节预览）"}</pre>
              {bytes?.body_truncated && (
                <p>
                  {guideText("http.verification.clienttests.001")}{" "}
                  {bytes?.body_length?.toLocaleString() ??
                    guideText("http.verification.clienttests.002")}
                  {guideText("http.verification.clienttests.003")}
                </p>
              )}
            </div>
          )}
          {bytes?.body_sha256 && (
            <div className="wire-hash">
              <span>{message.wire ? "原始报文" : "正文"} SHA256</span>
              <code>{bytes?.body_sha256}</code>
            </div>
          )}
          {message.expected_wire_sha256 && (
            <div className="wire-hash">
              <span>预设原始报文 SHA256</span>
              <code>{message.expected_wire_sha256}</code>
            </div>
          )}
        </>
      ) : (
        <p>{guideText("http.verification.clienttests.004")}</p>
      )}
    </div>
  );
}

export default function ClientTests({
  instance,
  hasUnappliedConfig,
  operationsLocked,
}: {
  instance: Target;
  hasUnappliedConfig: boolean;
  operationsLocked: boolean;
}) {
  const [path, setPath] = useState<TestPath>("/ok");
  const { snapshot, fetchError, startError, notice: sessionNotice, submitting, start } =
    useProtocolTests<TestSnapshot>(instance.id, "http_server");
  const current = snapshot?.current ?? null;
  const running = snapshot?.current?.status === "running";
  const disabled =
    operationsLocked ||
    !snapshot ||
    Boolean(fetchError) ||
    submitting ||
    running ||
    instance.status !== "running" ||
    !instance.enabled ||
    Boolean(instance.current_operation) ||
    !instance.applied_config;
  const checks = current?.report?.checks || [];
  const counts = resultCounts(checks);
  const paths = snapshot?.paths?.length ? snapshot.paths : testPaths;
  const sourceChanged = Boolean(
    current &&
    (instance.status !== "running" ||
      current.source_container_id !== instance.container_id ||
      !instance.applied_config ||
      !sameGeneratedConfig(current.applied_config, instance.applied_config)),
  );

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
      className="panel client-tests"
      aria-labelledby={`tests-${instance.id}`}
    >
      <div className="panel-heading">
        <h2 id={`tests-${instance.id}`}>内置客户端测试</h2>
      </div>
      <div className="client-tests-body">
        <p className="client-test-intro">
          {guideText("http.verification.clienttests.005")}
        </p>
        {hasUnappliedConfig && (
          <div className="test-config-notice">
            {guideText("http.verification.clienttests.006")}
          </div>
        )}
        <div className="test-controls">
          <label htmlFor={`test-path-${instance.id}`}>
            测试路径
            <select
              id={`test-path-${instance.id}`}
              value={path}
              onChange={(event) => setPath(event.target.value as TestPath)}
              disabled={submitting || running}
            >
              {paths.map((item) => (
                <option key={item} value={item}>
                  {item}
                </option>
              ))}
            </select>
          </label>
          <div className="test-method-buttons">
            {testMethods.map((method) => (
              <button
                type="button"
                className={`button ${method === "ALL" ? "primary" : ""}`}
                key={method}
                disabled={
                  disabled ||
                  !httpMethodsForPath(path).includes(method) ||
                  Boolean(snapshot && !snapshot.cases.includes(method))
                }
                onClick={() => void start({ method, path })}
              >
                {method === "ALL"
                  ? "全部测试"
                  : method === "GET"
                    ? "GET 测试"
                    : method}
              </button>
            ))}
          </div>
        </div>
        {!["/ok", "/chunked", "/close"].includes(path) && (
          <p className="test-config-notice">
            {guideText("http.verification.clienttests.007")}
            {path === "/head" || path === "/health"
              ? guideText("http.verification.clienttests.008")
              : guideText("http.verification.clienttests.009")}
          </p>
        )}
        {!instance.enabled || instance.status !== "running" ? (
          <p className="test-availability">
            {guideText("http.verification.clienttests.010")}
          </p>
        ) : instance.current_operation ? (
          <p className="test-availability">
            {guideText("http.verification.clienttests.011")}
          </p>
        ) : null}
        {fetchError && (
          <div className="test-error" role="alert">
            无法读取测试状态：{fetchError}
            {snapshot?.current && "。以下为最后获取的结果，当前状态待重新核对。"}
          </div>
        )}
        {startError && (
          <div className="test-error" role="alert">
            {startError}
          </div>
        )}
        {sessionNotice && (
          <div className="test-config-notice" role="status">
            {sessionNotice}
          </div>
        )}
        {submitting && !current && (
          <div className="test-awaiting" role="status">
            正在提交客户端测试…
          </div>
        )}
        {current ? (
          <div className="test-result" aria-live="polite">
            <div className="test-result-heading">
              <div>
                <span className={`test-status test-status-${current.status}`}>
                  {statuses[current.status]}
                </span>
                <strong>
                  {current.method === "ALL"
                    ? ["/ok", "/chunked", "/close"].includes(current.path)
                      ? "全部方法"
                      : "场景验证"
                    : current.method}{" "}
                  {current.path}
                </strong>
                <span className="test-elapsed">{testDurationLabel(current)}</span>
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
              <span>测试快照：{configDescription(current.applied_config)}</span>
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
                {guideText("http.verification.clienttests.012")}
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
            {checks.length > 0 && (
              <>
                <div className="test-counts">
                  共 {counts.total} 项 · 通过 {counts.passed} · 失败{" "}
                  {counts.failed}
                </div>
                <div className="test-check-list">
                  {checks.map((check, index) => (
                    <details
                      className={`test-check ${check.passed ? "passed" : "failed"}`}
                      key={`${current.id}-${index}`}
                      open={!check.passed}
                    >
                      <summary>
                        <span className="check-mark">
                          {check.passed ? "✓" : "!"}
                        </span>
                        <span className="test-check-name">{check.name}</span>
                        <span className="test-check-summary">
                          {check.request?.method} {check.request?.path}
                          {check.response?.status !== undefined
                            ? check.response.status === null
                              ? ` · ${httpResponseStatus(check.response)}`
                              : ` · HTTP ${check.response.status}`
                            : ""}
                        </span>
                        {check.seconds !== undefined ||
                        check.duration_ms !== undefined ? (
                          <span className="test-check-time">
                            {(
                              check.seconds ?? (check.duration_ms || 0) / 1000
                            ).toFixed(3)}{" "}
                            秒
                          </span>
                        ) : null}
                        <span className="test-check-outcome">
                          {check.passed ? "通过" : "失败"}
                        </span>
                      </summary>
                      {check.error && (
                        <p className="test-check-error">{check.error}</p>
                      )}
                      {check.expected_behavior && (
                        <p>
                          {guideText("http.verification.clienttests.013")}
                          {check.expected_behavior}
                        </p>
                      )}
                      {check.quiet_window_seconds !== undefined && (
                        <p>
                          {guideText("http.verification.clienttests.014")}
                          {check.quiet_window_seconds}
                          {guideText("http.verification.clienttests.015")}
                        </p>
                      )}
                      <div className="test-wire-grid">
                        <WireSummary title="请求" message={check.request} />
                        <WireSummary title="响应" message={check.response} />
                      </div>
                    </details>
                  ))}
                </div>
              </>
            )}
            {!checks.length && current.status === "running" && (
              <p className="test-empty">
                {guideText("http.verification.clienttests.016")}
              </p>
            )}
            {!checks.length && current.status !== "running" && (
              <p className="test-empty">
                {guideText("http.verification.clienttests.017")}
              </p>
            )}
          </div>
        ) : !submitting && !fetchError ? (
          <p className="test-empty">
            {guideText("http.verification.clienttests.018")}
          </p>
        ) : null}
      </div>
    </section>
  );
}
