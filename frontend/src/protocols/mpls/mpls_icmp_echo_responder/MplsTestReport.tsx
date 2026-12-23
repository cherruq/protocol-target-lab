import { boundedPreview, isMplsConfig } from "./mpls-config.ts";
import {
  mplsUnexpectedCount,
  mplsUnexpectedPeer,
  type MplsTestRun,
} from "./mpls-tests.ts";

export default function MplsTestReport({ run }: { run: MplsTestRun }) {
  if (!isMplsConfig(run.applied_config)) {
    return (
      <p className="test-error">
        MPLS 配置快照不匹配，无法展示分层报告详情。
      </p>
    );
  }
  const unexpected = mplsUnexpectedCount(run.report?.summary);
  const scenario = run.applied_config.scenario.mode;
  const isBoundary = run.method === "TX_BOUNDARY";

  return (
    <div className="mpls-report-box">
      <strong>
        验证层：{isBoundary ? "真实发送边界（tx_boundary）" : "以太网实收（ethernet_receive）"} · 目标场景：{scenario}
      </strong>
      <p>
        {isBoundary
          ? "此结果只确认真实内核 EINVAL (22) 拒绝、精确 13 字节帧内容、计数器增量及前后控制正常，不证明 13 字节以太网实收，也未使用任何替代传输。"
          : scenario === "normal"
            ? "普通场景要求客户端实收未打标签 0x0800 IPv4 ICMP Echo Reply 且校验和、标识、序列号与载荷完全匹配。"
            : "故障/静默场景按当前生效模式核对目标实际输出或静默窗口，通过仅代表故障行为正确，不等同于 normal 互通。"}
      </p>
      {scenario === "short-ethernet" && !isBoundary && (
        <p>
          13 字节短帧在标准 Linux 内核上被 AF_PACKET 拒绝（EINVAL 22）时会保留为环境受限（passed=false）；如需验证内核拒绝边界请运行独立用例 TX_BOUNDARY。
        </p>
      )}
      <p>
        静默窗关联意外响应数：
        {unexpected === null ? "未上报" : unexpected}
        （实际响应与计划数分开统计，TX 提交不等于对端实收）。
      </p>
      {run.report?.checks.map((check, i) => {
        const peer = mplsUnexpectedPeer(check.response);
        return peer && (peer.frames.length > 0 || (peer.total ?? 0) > 0) ? (
          <details key={i}>
            <summary>
              意外响应明细 · {check.name}（共{" "}
              {peer.total ?? peer.frames.length} 条）
            </summary>
            <p className="field-help">
              服务端截断状态：
              {peer.serverTruncated === null
                ? "未知"
                : peer.serverTruncated
                  ? "已截断"
                  : "未截断"}
              {peer.displayTruncated ? "；页面仅展示前 8 条。" : ""}
            </p>
            <pre className="mpls-wire">{boundedPreview(peer.frames).text}</pre>
          </details>
        ) : null;
      })}
      {run.report?.summary && (
        <>
          <h4>报告汇总统计（summary）</h4>
          <pre className="mpls-wire">
            {boundedPreview(run.report.summary).text}
          </pre>
        </>
      )}
    </div>
  );
}
