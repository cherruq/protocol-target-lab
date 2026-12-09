import { bfdDiagnosticLabels, bfdPeerObservation, type BfdRuntime } from "./bfd-runtime";

export default function BfdRuntimePanel({ runtime, heartbeatAge, unavailable }: {
  runtime: BfdRuntime | null;
  heartbeatAge: number;
  unavailable: string;
}) {
  const peer = runtime && bfdPeerObservation(runtime);
  return (
    <section className="panel" aria-labelledby="bfd-runtime-title">
      <div className="panel-heading">
        <h2 id="bfd-runtime-title">A 端运行详情</h2>
        <span className="muted">约每秒更新 · 只读</span>
      </div>
      {runtime ? (
        <div className="applied-config bfd-runtime-details">
          <dl>
            <div><dt>诊断</dt><dd>{runtime.diagnostic} · {bfdDiagnosticLabels[runtime.diagnostic] || "协议诊断"}</dd></div>
            <div><dt>对端 Discriminator</dt><dd>{peer?.discriminator ?? "未取得"}</dd></div>
            <div><dt>主循环心跳距今</dt><dd>{Math.ceil(heartbeatAge)} ms</dd></div>
            <div><dt>发送间隔 / 检测时间</dt><dd>{runtime.negotiated_tx_us === null ? "周期发送已抑制" : `${runtime.negotiated_tx_us} μs`} / {runtime.receive_detection_us} μs</dd></div>
            <div><dt>场景 / 阶段</dt><dd>{runtime.scenario.mode} / {runtime.scenario.phase}</dd></div>
            <div><dt>场景窗口 / Poll</dt><dd>{runtime.scenario.windows_started} / {runtime.scenario.poll_completed ? "已完成" : runtime.scenario.poll_started ? "已开始" : "尚未开始"}</dd></div>
            <div><dt>会话代次 / 对端身份</dt><dd>{runtime.epoch_id} / {runtime.epoch_peer_discriminator || "未取得"}</dd></div>
            <div><dt>接收 / 有效 / 拒绝</dt><dd>{runtime.counters.rx_total} / {runtime.counters.accepted} / {runtime.counters.rejected}</dd></div>
            <div><dt>周期发送 / Final / 抑制</dt><dd>{runtime.counters.tx_periodic} / {runtime.counters.tx_final} / {runtime.counters.suppressed}</dd></div>
          </dl>
        </div>
      ) : <p className="bfd-runtime-empty" role="status">{unavailable}</p>}
    </section>
  );
}
