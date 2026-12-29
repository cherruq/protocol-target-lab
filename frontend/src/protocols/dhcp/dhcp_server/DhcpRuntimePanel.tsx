import { guideText } from "../../../framework/protocol-description.ts";
import { boundedPreview } from "./dhcp-config.ts";
import {
  dhcpLocalReady,
  type DhcpInterface,
  type DhcpRuntime,
} from "./dhcp-runtime.ts";

function interfaceText(iface: DhcpInterface | null) {
  if (!iface) return "尚未获取";
  return `${iface.name} · ifindex ${iface.ifindex} / iflink ${iface.iflink} · ${iface.mac} · MTU ${iface.mtu}${
    iface.ipv4 ? ` · ${iface.ipv4}` : ""
  }`;
}

export default function DhcpRuntimePanel({
  runtime,
  workerAge,
  unavailable,
  error,
}: {
  runtime: DhcpRuntime | null;
  workerAge: number;
  unavailable: string;
  error: string;
}) {
  const ready = dhcpLocalReady(runtime, workerAge);

  return (
    <section className="panel" aria-label="DHCP 只读运行态、活动租约与报文计数">
      <div className="panel-heading">
        <h2>DHCP 运行态与活动租约表</h2>
        <span className="muted">私有观察 TCP 18091 · dnsmasq + AF_PACKET</span>
      </div>
      <div className="dhcp-runtime-body">
        <p className="field-help">{guideText("dhcp.runtime.bounds")}</p>
        {error && (
          <div className="test-error" role="alert">
            {error}
          </div>
        )}
        {!runtime ? (
          <p className="dhcp-runtime-empty" role="status">
            {unavailable}
          </p>
        ) : (
          <div className="dhcp-runtime-details">
            <dl>
              <div>
                <dt>守护进程状态</dt>
                <dd>
                  {ready ? "dnsmasq 已就绪（UDP 67）" : "状态待确认"} · dnsmasq{" "}
                  {runtime.dnsmasq.version} · PID{" "}
                  {runtime.dnsmasq.pid ?? "未知"} ·{" "}
                  {runtime.dnsmasq.authoritative ? "权威模式" : "非权威模式"}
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
                <dt>子网与地址池</dt>
                <dd>
                  {runtime.dnsmasq.subnet_cidr} · Server{" "}
                  {runtime.dnsmasq.server_ip} · GW {runtime.dnsmasq.gateway_ip}{" "}
                  · 池 {runtime.dnsmasq.pool_start}–{runtime.dnsmasq.pool_end}（
                  {runtime.dnsmasq.lease_seconds}s）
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
              className="dhcp-counter-grid"
              aria-label="AF_PACKET UDP 67/68 DHCP 报文计数"
            >
              <div className="dhcp-counter-card">
                <span>DISCOVER</span>
                <strong>{runtime.counters.discover}</strong>
              </div>
              <div className="dhcp-counter-card">
                <span>OFFER</span>
                <strong>{runtime.counters.offer}</strong>
              </div>
              <div className="dhcp-counter-card">
                <span>REQUEST</span>
                <strong>{runtime.counters.request}</strong>
              </div>
              <div className="dhcp-counter-card">
                <span>ACK</span>
                <strong>{runtime.counters.ack}</strong>
              </div>
              <div className="dhcp-counter-card">
                <span>NAK</span>
                <strong>{runtime.counters.nak}</strong>
              </div>
              <div className="dhcp-counter-card">
                <span>RELEASE</span>
                <strong>{runtime.counters.release}</strong>
              </div>
              <div className="dhcp-counter-card">
                <span>DECLINE / INFORM</span>
                <strong>
                  {runtime.counters.decline} / {runtime.counters.inform}
                </strong>
              </div>
              <div className="dhcp-counter-card">
                <span>异常报文</span>
                <strong>{runtime.counters.malformed}</strong>
              </div>
            </div>

            <h3>活动租约表（dnsmasq.leases）</h3>
            {runtime.dnsmasq.leases_truncated && (
              <p className="field-help">租约列表因 64 KiB 响应上限已截断展示。</p>
            )}
            {runtime.dnsmasq.leases.length === 0 ? (
              <p className="field-help">当前隔离数据网桥上暂无活动 DHCPv4 租约。</p>
            ) : (
              <div className="dhcp-table-wrap">
                <table className="dhcp-lease-table">
                  <thead>
                    <tr>
                      <th>分配 IP</th>
                      <th>客户端 MAC</th>
                      <th>主机名</th>
                      <th>剩余租期</th>
                      <th>Client ID</th>
                    </tr>
                  </thead>
                  <tbody>
                    {runtime.dnsmasq.leases.map((lease) => (
                      <tr key={`${lease.ip}-${lease.mac}`}>
                        <td>
                          <code>{lease.ip}</code>
                        </td>
                        <td>
                          <code>{lease.mac}</code>
                        </td>
                        <td>{lease.hostname || "-"}</td>
                        <td>{lease.expires_in_seconds}s</td>
                        <td>
                          <code>{lease.client_id || "-"}</code>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <details>
              <summary>
                查看最近 DHCP 报文事件与源身份（共{" "}
                {runtime.recent_events.length} 条）
              </summary>
              <pre className="dhcp-wire">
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
