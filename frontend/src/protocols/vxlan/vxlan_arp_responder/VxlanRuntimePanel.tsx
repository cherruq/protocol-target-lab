import { guideText } from "../../../framework/protocol-description.ts";
import { vxlanModeLabels, type VxlanMode } from "./vxlan-config.ts";
import { vxlanRuntimeIsReady, type VxlanRuntime } from "./vxlan-runtime.ts";

export default function VxlanRuntimePanel({
  runtime,
  heartbeatAge,
  unavailable,
  error,
}: {
  runtime: VxlanRuntime | null;
  heartbeatAge: number;
  unavailable: string;
  error?: string;
}) {
  const fresh = vxlanRuntimeIsReady(runtime, heartbeatAge);
  return (
    <section className="panel" aria-labelledby="vxlan-runtime-title">
      <div className="panel-heading">
        <h2 id="vxlan-runtime-title">VXLAN 只读运行态</h2>
        <span className="muted">私有回环观察器 · 约每秒更新</span>
      </div>
      <div className="vxlan-runtime-body">
        <p className="field-help">{guideText("vxlan.runtime.bounds")}</p>
        {error && (
          <div className="test-error" role="alert">
            {error}
          </div>
        )}
        {!runtime ? (
          <p className="vxlan-runtime-empty" role="status">
            {unavailable}
          </p>
        ) : (
          <div className="vxlan-runtime-details">
            <dl>
              <div>
                <dt>本地服务</dt>
                <dd>
                  {fresh
                    ? "就绪 · 主循环心跳正常"
                    : "心跳或状态时效待确认，不宣称就绪"}
                </dd>
              </div>
              <div>
                <dt>主循环心跳距今</dt>
                <dd>
                  {Number.isFinite(heartbeatAge)
                    ? `${Math.ceil(heartbeatAge)} ms`
                    : "待确认"}
                </dd>
              </div>
              <div>
                <dt>接收 / 发送源端口</dt>
                <dd>
                  {runtime.receiver.bind_ip}:{runtime.receiver.port} /{" "}
                  {runtime.receiver.source_port}
                </dd>
              </div>
              <div>
                <dt>固定对端接收入口</dt>
                <dd>
                  {runtime.receiver.peer_ip}:{runtime.receiver.peer_port}
                </dd>
              </div>
              <div>
                <dt>模式 / VNI / 内层长度</dt>
                <dd>
                  {vxlanModeLabels[runtime.scenario.mode as VxlanMode] ||
                    runtime.scenario.mode}{" "}
                  / {runtime.vni} / {runtime.reply_inner_size} 字节（不含 FCS）
                </dd>
              </div>
              <div>
                <dt>最近合法 Request 距今</dt>
                <dd>
                  {runtime.last_valid_request_age_ms === null
                    ? "尚未收到合法 Request"
                    : `${runtime.last_valid_request_age_ms} ms（采样时）`}
                </dd>
              </div>
              <div>
                <dt>接收 / 合法 / 拒绝</dt>
                <dd>
                  {runtime.counters.received} / {runtime.counters.accepted} /{" "}
                  {runtime.counters.rejected}
                </dd>
              </div>
              <div>
                <dt>实际发送 / 正常 Reply / 抑制</dt>
                <dd>
                  {runtime.counters.tx_actual} /{" "}
                  {runtime.counters.normal_replies} /{" "}
                  {runtime.counters.suppressed}
                </dd>
              </div>
              <div>
                <dt>下个请求 / 事件 ID</dt>
                <dd>
                  {runtime.next_request_id} / {runtime.next_event_id}
                </dd>
              </div>
              <div>
                <dt>事件淘汰 / 日志丢弃</dt>
                <dd>
                  {runtime.cache_evictions} / {runtime.counters.log_dropped}
                </dd>
              </div>
            </dl>
          </div>
        )}
      </div>
    </section>
  );
}
