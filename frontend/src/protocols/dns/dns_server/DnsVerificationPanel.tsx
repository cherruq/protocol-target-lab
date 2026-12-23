import { useEffect, useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import useProtocolTests from "../../../shared/useProtocolTests";
import {
  dnsCaseLabels,
  dnsDescription,
  sameDnsConfig,
  type DnsConfig,
} from "./dns-config.ts";

type DnsCheck = {
  name: string;
  passed: boolean;
  error?: string;
  seconds?: number;
  request?: Record<string, unknown>;
  response?: Record<string, unknown>;
};

type DnsRun = {
  id: string;
  instance_id: string;
  method: string;
  path: string;
  status: "running" | "passed" | "failed" | "error" | "interrupted";
  started_at: number;
  finished_at: number | null;
  source_container_id: string;
  container_name: string;
  applied_config: DnsConfig;
  report: {
    passed: boolean;
    checks: DnsCheck[];
    seconds?: number;
    error?: string;
    exit_code?: number | null;
    summary?: { total?: number; passed?: number; failed?: number };
    wire_previews_omitted?: string;
  } | null;
  error: string | null;
  cleanup_complete: boolean;
};

type DnsTestSnapshot = {
  session_id: string;
  cases: string[];
  paths: string[];
  case_labels?: Record<string, string>;
  path_label?: string;
  current: DnsRun | null;
};

type Target = {
  id: string;
  status: string;
  enabled: boolean;
  current_operation: unknown;
  container_id: string | null;
  applied_config: DnsConfig | null;
};

const statuses: Record<DnsRun["status"], string> = {
  running: "测试运行中",
  passed: "测试通过",
  failed: "测试失败",
  error: "环境错误",
  interrupted: "测试已中断",
};

function WireCard({
  title,
  value,
}: {
  title: string;
  value?: Record<string, unknown>;
}) {
  const question =
    value?.question && typeof value.question === "object"
      ? (value.question as Record<string, unknown>)
      : null;
  const wire =
    value?.wire && typeof value.wire === "object"
      ? (value.wire as Record<string, unknown>)
      : value;
  const qtype = value?.qtype ?? question?.qtype;
  const typeName = (type: unknown) =>
    ({ "1": "A", "28": "AAAA", "16": "TXT" })[String(type)] || String(type);
  const rcodeName = (code: unknown) =>
    ({
      "0": "NOERROR",
      "1": "FORMERR",
      "2": "SERVFAIL",
      "3": "NXDOMAIN",
      "4": "NOTIMP",
      "5": "REFUSED",
    })[String(code)] || "未知";
  const fields: Array<[string, unknown]> = [
    ["传输", value?.transport],
    ["查询名称", value?.name ?? question?.name ?? value?.fixture],
    [
      "查询类型",
      qtype === undefined ? undefined : `${typeName(qtype)} (${qtype})`,
    ],
    ["事务 ID", value?.transaction_id],
    [
      "DNS RCODE",
      value?.rcode === undefined
        ? undefined
        : `${value.rcode} (${rcodeName(value.rcode)})`,
    ],
    [
      "报文原长度",
      typeof wire?.length === "number"
        ? `${wire.length.toLocaleString()} 字节`
        : undefined,
    ],
    [
      "TCP 帧长度",
      typeof value?.frame_length === "number"
        ? `${value.frame_length.toLocaleString()} 字节（2 字节长度前缀）`
        : undefined,
    ],
  ];
  const answers = Array.isArray(value?.answers)
    ? (value.answers as Array<Record<string, unknown>>)
    : null;

  return (
    <div className="wire-summary">
      <h4>{title}</h4>
      {value ? (
        <>
          <dl>
            {fields
              .filter(([, field]) => field !== undefined && field !== null)
              .map(([label, field]) => (
                <div key={label}>
                  <dt>{label}</dt>
                  <dd>{String(field)}</dd>
                </div>
              ))}
          </dl>
          {answers && (
            <div className="dns-answers">
              <h4>应答记录（{answers.length}）</h4>
              {answers.length > 0 ? (
                <ul>
                  {answers.map((answer, idx) => (
                    <li key={idx}>
                      <code>
                        {String(answer.name)}{" "}
                        {String(answer.record_type ?? typeName(answer.type_id))}{" "}
                        {String(answer.value)}
                      </code>
                      <span>TTL {String(answer.ttl)} 秒</span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="muted">空应答记录集</p>
              )}
            </div>
          )}
          {typeof wire?.hex === "string" && (
            <div className="wire-body">
              <span>
                DNS 报文十六进制预览 · {wire.truncated ? "已截断" : "完整"}
              </span>
              <pre>{wire.hex || "（空字节预览）"}</pre>
              {Boolean(wire.truncated) && (
                <p>
                  仅显示前 128 字节；原始长度为{" "}
                  {typeof wire.length === "number"
                    ? wire.length.toLocaleString()
                    : "未知"}{" "}
                  字节。
                </p>
              )}
            </div>
          )}
          {typeof wire?.sha256 === "string" && (
            <div className="wire-hash">
              <span>报文 SHA256</span>
              <code>{wire.sha256}</code>
            </div>
          )}
          <details className="wire-headers">
            <summary>完整结构化摘要</summary>
            <pre className="dns-wire">{JSON.stringify(value, null, 2)}</pre>
          </details>
        </>
      ) : (
        <p className="muted">本项未提供此方向的收发摘要。</p>
      )}
    </div>
  );
}

export default function DnsVerificationPanel({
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
  } = useProtocolTests<DnsTestSnapshot>(instance.id, "dns_server");
  const [path, setPath] = useState("ALL");

  const paths = snapshot?.paths ?? ["ALL"];
  const cases = snapshot?.cases ?? [];

  useEffect(() => {
    if (!paths.includes(path)) setPath("ALL");
  }, [paths, path]);

  const current = snapshot?.current ?? null;
  const running = snapshot?.current?.status === "running";
  const legacyFixtures = snapshot?.path_label
    ? snapshot.path_label === "固定场景"
    : instance.applied_config?.response_profile === "legacy-fixtures";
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
        !sameDnsConfig(current.applied_config, instance.applied_config)),
  );

  const labelFor = (method: string) =>
    snapshot?.case_labels?.[method] || dnsCaseLabels[method] || method;

  const transportCompatible = (method: string) => {
    if (!legacyFixtures || path === "ALL" || method === "ALL") return true;
    return path.startsWith("stream/") ? method !== "UDP" : method === "UDP";
  };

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
      className="panel dns-tests"
      aria-labelledby={`dns-tests-${instance.id}`}
    >
      <div className="panel-heading">
        <h2 id={`dns-tests-${instance.id}`}>内置客户端测试</h2>
        <span className="muted">
          {snapshot?.path_label || (legacyFixtures ? "固定场景" : "查询名称")}
        </span>
      </div>
      <div className="dns-tests-body">
        <p className="field-help">{guideText("dns.verification.scope")}</p>
        {hasUnappliedConfig && (
          <div className="test-config-notice">
            存在未应用的配置修改；内置测试使用当前生效配置快照，不会自动保存或重启 DNS 服务。
          </div>
        )}
        <div className="dns-test-controls">
          <label htmlFor="dns-test-path">
            {legacyFixtures ? "固定场景" : "查询名称"}
            <select
              id="dns-test-path"
              value={path}
              onChange={(event) => setPath(event.target.value)}
              disabled={submitting || running}
            >
              {paths.map((item) => (
                <option key={item} value={item}>
                  {item === "ALL"
                    ? legacyFixtures
                      ? "全部场景"
                      : "全部配置名称"
                    : item}
                </option>
              ))}
            </select>
          </label>
          <div className="dns-case-buttons">
            {["UDP", "TCP", "TLS", "ALL"].map((method) => (
              <button
                type="button"
                key={method}
                className={`button ${method === "ALL" ? "primary" : ""}`}
                disabled={
                  disabled ||
                  !cases.includes(method) ||
                  !transportCompatible(method)
                }
                onClick={() => void start({ method, path })}
              >
                {labelFor(method)}
              </button>
            ))}
          </div>
        </div>
        {!instance.enabled || instance.status !== "running" ? (
          <p className="field-help">
            启动 DNS 服务并确认运行就绪后，可发起客户端测试。
          </p>
        ) : instance.current_operation ? (
          <p className="field-help">协议操作进行中，完成后可发起客户端测试。</p>
        ) : null}
        {fetchError && (
          <div className="test-error" role="alert">
            无法读取 DNS 测试状态：{fetchError}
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
            正在提交 DNS 客户端测试…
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
                  {labelFor(current.method)} ·{" "}
                  {current.path === "ALL"
                    ? current.applied_config.response_profile ===
                      "legacy-fixtures"
                      ? "全部场景"
                      : "全部配置名称"
                    : current.path}
                </strong>
                {typeof current.report?.seconds === "number" && (
                  <span className="muted">
                    客户端耗时 {current.report.seconds.toFixed(3)} 秒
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
              <span>测试快照：{dnsDescription(current.applied_config)}</span>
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
                此结果来自先前的被测容器或配置快照，不代表当前 DNS 服务的新状态。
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
            {current.report?.wire_previews_omitted && (
              <p className="test-config-notice">
                已按 768 KiB 报告预算省略部分十六进制预览，保留全部语义检查结果、原长度与 SHA-256。
              </p>
            )}
            {checks.length > 0 ? (
              <>
                <p className="dns-test-counts">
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
                        <WireCard title="DNS 请求" value={check.request} />
                        <WireCard title="DNS 响应" value={check.response} />
                      </div>
                    </details>
                  ))}
                </div>
              </>
            ) : (
              <p className="field-help">
                {current.status === "running"
                  ? "正在发送 DNS 查询并收集实际响应，结果将自动刷新。"
                  : "没有可展示的逐项结果，请查看本次测试状态与错误原因。"}
              </p>
            )}
          </div>
        ) : !submitting && !fetchError ? (
          <p className="field-help">
            尚无 DNS 客户端结果。仅保留当前或最后一次测试，不保存历史记录。
          </p>
        ) : null}
      </div>
    </section>
  );
}
