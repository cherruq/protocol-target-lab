import { guideText } from "../../../framework/protocol-description.ts";
import { boundedPreview } from "./mpls-config.ts";
import {
  mplsRuntimeIsReady,
  mplsRuntimeScenario,
  type MplsRuntime,
} from "./mpls-runtime.ts";

export default function MplsRuntimePanel({
  runtime: r,
  heartbeatAge,
  unavailable,
  error,
}: {
  runtime: MplsRuntime | null;
  heartbeatAge: number;
  unavailable: string;
  error: string;
}) {
  const fresh = mplsRuntimeIsReady(r, heartbeatAge);

  return (
    <section className="panel" aria-label="MPLS 只读运行态">
      <div className="panel-heading">
        <h2>MPLS 只读运行态</h2>
        <span className="muted">私有观察器 TCP 18089 · PID 1 /proc 交叉核验</span>
      </div>
      <div className="mpls-runtime-body">
        <p className="field-help">{guideText("mpls.runtime.bounds")}</p>
        {error && (
          <div className="test-error" role="alert">
            {error}
          </div>
        )}
        {!r ? (
          <p className="mpls-runtime-empty" role="status">
            {unavailable}
          </p>
        ) : (
          <div className="mpls-runtime-details">
            <dl>
              <div>
                <dt>本地软件服务</dt>
                <dd>
                  {fresh
                    ? "就绪 · 实际接口 / socket / cBPF filter / 主循环健康"
                    : "本地就绪或心跳时效待确认"}
                  ；不等于对端实收
                </dd>
              </div>
              <div>
                <dt>主循环心跳年龄</dt>
                <dd>
                  {Number.isFinite(heartbeatAge)
                    ? `${Math.ceil(heartbeatAge)} ms`
                    : "待确认"}
                </dd>
              </div>
              <div>
                <dt>实际以太网接口</dt>
                <dd>
                  {r.interface.name} · ifindex {r.interface.ifindex} ·{" "}
                  {r.interface.mac} · MTU {r.interface.mtu}
                </dd>
              </div>
              <div>
                <dt>链路 / 场景 / 标签 / TTL</dt>
                <dd>
                  {r.link_mode} / {mplsRuntimeScenario(r.scenario)} · label{" "}
                  {r.label} · reply_ttl {r.reply_ttl}
                </dd>
              </div>
              <div>
                <dt>boot_id / runtime_id</dt>
                <dd>
                  {r.boot_id} / {r.runtime_id}
                </dd>
              </div>
              <div>
                <dt>cBPF 内核过滤器</dt>
                <dd>
                  {r.filter.name} · {r.filter.attached ? "已挂载核对" : "未就绪"}{" "}
                  · inode {r.filter.packet_socket_inode} ·{" "}
                  {r.filter.sha256.slice(0, 16)}…
                </dd>
              </div>
              <div>
                <dt>PACKET_AUXDATA / 运行时长</dt>
                <dd>
                  {r.packet_auxdata ? "已启用" : "未启用"} ·{" "}
                  {(r.uptime_ms / 1000).toFixed(1)} s
                </dd>
              </div>
              <div>
                <dt>接收 / 接受 / 拒绝 / TTL 过期</dt>
                <dd>
                  {r.counters.rx_frames} / {r.counters.accepted} /{" "}
                  {r.counters.rejected} / {r.counters.expired}
                </dd>
              </div>
              <div>
                <dt>TX 提交 / 静默抑制 / TX 错误</dt>
                <dd>
                  {r.counters.tx_submitted} / {r.counters.suppressed} /{" "}
                  {r.counters.tx_error}
                </dd>
              </div>
              <div>
                <dt>忽略 / 日志丢弃</dt>
                <dd>
                  {r.counters.ignored} / {r.counters.log_dropped}
                </dd>
              </div>
            </dl>

            <h3>最近实际请求（当前 boot 历史）</h3>
            <pre className="mpls-wire">
              {r.last_request
                ? boundedPreview(r.last_request).text
                : "尚无实际记录；不从配置或就绪状态伪造帧。"}
            </pre>

            <h3>最近输出提交 / 抑制 / TX 错误（当前 boot 历史）</h3>
            <pre className="mpls-wire">
              {r.last_output
                ? boundedPreview(r.last_output).text
                : "尚无实际记录；不从配置或就绪状态伪造帧。"}
            </pre>

            <details>
              <summary>查看内核 cBPF 过滤器只读回读指令（4 指令）</summary>
              <pre className="mpls-wire">
                {boundedPreview({
                  name: r.filter.name,
                  sha256: r.filter.sha256,
                  instructions: r.filter.instructions,
                }).text}
              </pre>
            </details>
          </div>
        )}
      </div>
    </section>
  );
}
