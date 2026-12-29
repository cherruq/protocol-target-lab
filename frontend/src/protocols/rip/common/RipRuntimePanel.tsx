import { guideText } from "../../../framework/protocol-description.ts";
import { boundedPreview, type RipSpec } from "./rip-config.ts";
import {
  ripLocalReady,
  type RipInterface,
  type RipRuntime,
} from "./rip-runtime.ts";

function interfaceText(iface: RipInterface | null) {
  if (!iface) return "尚未获取";
  return `${iface.name} · ifindex ${iface.ifindex} / iflink ${iface.iflink} · ${iface.mac} · MTU ${iface.mtu}${
    iface.ipv4 ? ` · ${iface.ipv4}` : ""
  }`;
}

export default function RipRuntimePanel({
  spec,
  runtime,
  workerAge,
  unavailable,
  error,
}: {
  spec: RipSpec;
  runtime: RipRuntime | null;
  workerAge: number;
  unavailable: string;
  error: string;
}) {
  const ready = ripLocalReady(runtime, workerAge);

  return (
    <section
      className="panel"
      aria-label={`${spec.displayName} 只读运行态、BIRD 路由表与报文计数`}
    >
      <div className="panel-heading">
        <h2>BIRD 路由表与运行态观测</h2>
        <span className="muted">
          私有观察 TCP {spec.observerPort} · bird.ctl + AF_PACKET
        </span>
      </div>
      <div className="rip-runtime-body">
        <p className="field-help">{guideText("rip.common.runtime")}</p>
        {error && (
          <div className="test-error" role="alert">
            {error}
          </div>
        )}
        {!runtime ? (
          <p className="rip-runtime-empty" role="status">
            {unavailable}
          </p>
        ) : (
          <div className="rip-runtime-details">
            <dl>
              <div>
                <dt>守护进程状态</dt>
                <dd>
                  {ready ? "BIRD 已就绪（UDP 520）" : "状态待确认"} · BIRD{" "}
                  {runtime.bird.version} · PID {runtime.bird.pid ?? "未知"} ·{" "}
                  {spec.rfcLabel}
                  {spec.supportsAuth && runtime.bird.auth_mode
                    ? ` · 认证 ${runtime.bird.auth_mode}`
                    : ""}
                </dd>
              </div>
              <div>
                <dt>主循环心跳延迟</dt>
                <dd>
                  {Number.isFinite(workerAge)
                    ? `${Math.ceil(workerAge)} ms`
                    : "未知"}
                </dd>
              </div>
              <div>
                <dt>路由器标识与网段</dt>
                <dd>
                  Router ID {runtime.bird.router_id} ·{" "}
                  {runtime.bird.subnet_cidr} · Router {runtime.bird.router_ip} ·
                  Peer {runtime.bird.peer_ip} · 更新 {runtime.bird.update_time}s
                  / 超时 {runtime.bird.timeout_time}s
                </dd>
              </div>
              <div>
                <dt>管理接口（management）</dt>
                <dd>{interfaceText(runtime.interfaces.management)}</dd>
              </div>
              <div>
                <dt>数据接口（data）</dt>
                <dd>{interfaceText(runtime.interfaces.data)}</dd>
              </div>
            </dl>

            <div
              className="rip-counter-grid"
              aria-label="AF_PACKET UDP 520 RIP 报文计数"
            >
              <div className="rip-counter-card">
                <span>TX Request</span>
                <strong>{runtime.counters.tx_request}</strong>
              </div>
              <div className="rip-counter-card">
                <span>TX Response</span>
                <strong>{runtime.counters.tx_response}</strong>
              </div>
              <div className="rip-counter-card">
                <span>RX Request</span>
                <strong>{runtime.counters.rx_request}</strong>
              </div>
              <div className="rip-counter-card">
                <span>RX Response</span>
                <strong>{runtime.counters.rx_response}</strong>
              </div>
              <div className="rip-counter-card">
                <span>异常报文</span>
                <strong>{runtime.counters.malformed}</strong>
              </div>
            </div>

            <h3>BIRD 实时路由表（show route）</h3>
            {runtime.bird.routes_truncated && (
              <p className="field-help">路由列表因 64 KiB 响应上限已截断展示。</p>
            )}
            {runtime.bird.routes.length === 0 ? (
              <p className="field-help">当前 BIRD master4 路由表为空。</p>
            ) : (
              <div className="rip-table-wrap">
                <table className="rip-route-table">
                  <thead>
                    <tr>
                      <th>目标前缀</th>
                      <th>来源</th>
                      <th>下一跳</th>
                      <th>Metric</th>
                      <th>出接口</th>
                    </tr>
                  </thead>
                  <tbody>
                    {runtime.bird.routes.map((route) => (
                      <tr key={`${route.protocol}-${route.prefix}-${route.next_hop ?? "local"}`}>
                        <td>
                          <code>{route.prefix}</code>
                        </td>
                        <td>
                          <code>{route.source}</code> ({route.protocol})
                        </td>
                        <td>
                          <code>{route.next_hop || "local (static)"}</code>
                        </td>
                        <td>{route.metric}</td>
                        <td>
                          <code>{route.interface || "-"}</code>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <h3>RIP 活跃邻居（show rip neighbors）</h3>
            {runtime.bird.neighbors.length === 0 ? (
              <p className="field-help">尚无活跃 RIP 邻居。</p>
            ) : (
              <div className="rip-table-wrap">
                <table className="rip-route-table">
                  <thead>
                    <tr>
                      <th>邻居 IP</th>
                      <th>接口</th>
                      <th>接口 Metric</th>
                      <th>学习路由数</th>
                      <th>最近活跃</th>
                    </tr>
                  </thead>
                  <tbody>
                    {runtime.bird.neighbors.map((nbr) => (
                      <tr key={`${nbr.ip}-${nbr.interface}`}>
                        <td>
                          <code>{nbr.ip}</code>
                        </td>
                        <td>
                          <code>{nbr.interface}</code>
                        </td>
                        <td>{nbr.metric}</td>
                        <td>{nbr.routes}</td>
                        <td>{nbr.seen}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <details>
              <summary>
                查看最近 RIP 报文事件与源身份（共{" "}
                {runtime.recent_events.length} 条）
              </summary>
              <pre className="rip-wire">
                {
                  boundedPreview({
                    boot_id: runtime.boot_id,
                    runtime_id: runtime.runtime_id,
                    config_sha256: runtime.config_sha256,
                    last_packet: runtime.last_packet,
                    recent_events: runtime.recent_events,
                  }).text
                }
              </pre>
            </details>
          </div>
        )}
      </div>
    </section>
  );
}
