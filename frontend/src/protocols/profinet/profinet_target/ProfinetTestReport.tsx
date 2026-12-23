import {
  boundedPreview,
  isProfinetConfig,
} from "./profinet-config.ts";
import {
  profinetActualCount,
  profinetWriteMethod,
  type ProfinetTestRun,
} from "./profinet-tests.ts";

export default function ProfinetTestReport({
  run,
}: {
  run: ProfinetTestRun;
}) {
  if (!isProfinetConfig(run.applied_config)) {
    return (
      <p className="test-error">
        测试快照缺少合法的 PROFINET 配置结构，无法核对场景归因。
      </p>
    );
  }
  const write = profinetWriteMethod(run.method);

  return (
    <div className="profinet-report-box">
      <strong>
        本次测试生效故障场景 · PTCP-N：{run.applied_config.ptcp_n.scenario.mode}{" "}
        / PTCP-F：{run.applied_config.ptcp_f.scenario.mode}
      </strong>
      <p className="field-help">
        三节点始终并发响应；Delay 请求会同时收集另一 Delay 节点的合法回复，并与当前选中用例分别计数。
      </p>
      <dl className="profinet-report-dl">
        {(
          [
            ["actual_requests", "实际发送请求帧"],
            ["actual_responses", "实际收到回复帧"],
            ["matched_responses", "选中目标匹配回复"],
            ["other_node_responses", "另一 Delay 节点回复"],
            ["unexpected_responses", "意外/未归因回复"],
          ] as const
        ).map(([key, label]) => (
          <div key={key}>
            <dt>{label}</dt>
            <dd>{profinetActualCount(run.report?.summary, key) ?? "未提供"}</dd>
          </div>
        ))}
      </dl>
      {write && (
        <>
          <strong>
            临时写入恢复状态：
            {run.report?.restoration_complete === true
              ? "已完整恢复 current / NV / OS 基线"
              : run.report?.restoration_complete === false
                ? "未确认恢复完成"
                : "未知"}
          </strong>
          <p className="field-help">
            容器清理不等于恢复完成；若期间出现外部并发改动，测试端拒绝覆盖并报失败。
          </p>
          {run.report?.restoration !== undefined && (
            <pre className="profinet-wire">
              {boundedPreview(run.report.restoration).text}
            </pre>
          )}
        </>
      )}
      {run.method === "DCP_SIGNAL" && (
        <p className="field-help">
          DCP_SIGNAL 核验原生软件 LED 回调的 3×1 Hz（True/False 交替共 6 次）时序，不代表物理硬件 LED。
        </p>
      )}
      {run.report?.summary && (
        <details>
          <summary>查看完整报告摘要 JSON</summary>
          <pre className="profinet-wire">
            {boundedPreview(run.report.summary).text}
          </pre>
        </details>
      )}
    </div>
  );
}
