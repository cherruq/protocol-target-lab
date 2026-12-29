import { guideText } from "../../../framework/protocol-description.ts";
import { boundedPreview } from "./lldp-config.ts";
import {
  lldpLocalReady,
  type LldpInterface,
  type LldpRuntime,
} from "./lldp-runtime.ts";

function interfaceText(iface: LldpInterface | null) {
  if (!iface) return "尚未获取";
  return `${iface.name} · ifindex ${iface.ifindex} / iflink ${iface.iflink} · ${iface.mac} · MTU ${iface.mtu}${
    iface.ipv4 ? ` · ${iface.ipv4}` : ""
  }`;
}

export default function LldpRuntimePanel({
  runtime,
  workerAge,
  unavailable,
  error,
}: {
  runtime: LldpRuntime | null;
  workerAge: number;
  unavailable: string;
  error: string;
}) {
  const ready = lldpLocalReady(runtime, workerAge);

  return (
    <section className="panel" aria-label="LLDP 只读运行态与邻居发现表">
      <div className="panel-heading">
        <h2>LLDP 运行态与邻居表</h2>
        <span className="muted">私有观察 TCP 18090 · lldpd + AF_PACKET</span>
      </div>
      <div className="lldp-runtime-body">
        <p className="field-help">{guideText("lldp.runtime.bounds")}</p>
        {error && (
          <div className="test-error" role="alert">
            {error}
          </div>
        )}
        {!runtime ? (
          <p className="lldp-runtime-empty" role="status">
            {unavailable}
          </p>
        ) : (
          <div className="lldp-runtime-details">
            <dl>
              <div>
                <dt>守护进程状态</dt>
                <dd>
                  {ready ? "lldpd 已就绪" : "状态待确认"} · lldpd{" "}
                  {runtime.lldpd.version} · PID {runtime.lldpd.pid ?? "未知"} ·{" "}
                  {runtime.lldpd.receive_only ? "只接收（rx-only）" : "收发（rx-and-tx）"}
                </dd>
              </div>
              <div>
                <dt>主循环心跳延迟</dt>
                <dd>
                  {Number.isFinite(workerAge) ? `${Math.ceil(workerAge)} ms` : "未知"}
                </dd>
              </div>
              <div>
                <dt>本机 Chassis</dt>
                <dd>
                  {runtime.lldpd.chassis.system_name || "未知"} · ID{" "}
                  {runtime.lldpd.chassis.chassis_id || "未知"}（
                  {runtime.lldpd.chassis.chassis_id_type || "-"}）· TTL{" "}
                  {runtime.lldpd.expected_ttl}s
                </dd>
              </div>
              <div>
                <dt>本机系统描述</dt>
                <dd>{runtime.lldpd.chassis.system_description || "未提供"}</dd>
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

            <div className="lldp-counter-grid" aria-label="AF_PACKET 0x88CC 帧计数">
              <div className="lldp-counter-card">
                <span>TX LLDPDU</span>
                <strong>{runtime.counters.tx_frames}</strong>
              </div>
              <div className="lldp-counter-card">
                <span>RX LLDPDU</span>
                <strong>{runtime.counters.rx_frames}</strong>
              </div>
              <div className="lldp-counter-card">
                <span>异常帧（Malformed）</span>
                <strong>{runtime.counters.malformed_rx_frames}</strong>
              </div>
              <div className="lldp-counter-card">
                <span>TTL=0 关闭帧</span>
                <strong>{runtime.counters.shutdown_rx_frames}</strong>
              </div>
            </div>

            <h3>已发现邻居（lldpcli show neighbors）</h3>
            {runtime.lldpd.neighbors.length === 0 ? (
              <p className="field-help">当前数据网桥上暂无活动 LLDP 邻居。</p>
            ) : (
              <div className="lldp-table-wrap">
                <table className="lldp-neighbor-table">
                  <thead>
                    <tr>
                      <th>系统名称</th>
                      <th>Chassis ID</th>
                      <th>Port ID</th>
                      <th>端口描述</th>
                      <th>TTL</th>
                      <th>存活时间</th>
                    </tr>
                  </thead>
                  <tbody>
                    {runtime.lldpd.neighbors.map((n, index) => (
                      <tr key={`${n.chassis_id ?? "c"}-${n.port_id ?? index}`}>
                        <td>{n.system_name || "-"}</td>
                        <td>
                          <code>{n.chassis_id || "-"}</code>
                        </td>
                        <td>
                          <code>{n.port_id || "-"}</code>
                        </td>
                        <td>{n.port_description || "-"}</td>
                        <td>{n.ttl !== null ? `${n.ttl}s` : "-"}</td>
                        <td>{n.age || "-"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <details>
              <summary>
                查看最近 LLDP 帧事件与源身份（共 {runtime.recent_events.length} 条）
              </summary>
              <pre className="lldp-wire">
                {
                  boundedPreview({
                    boot_id: runtime.boot_id,
                    runtime_id: runtime.runtime_id,
                    config_sha256: runtime.config_sha256,
                    last_tx: runtime.last_tx,
                    last_rx: runtime.last_rx,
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
