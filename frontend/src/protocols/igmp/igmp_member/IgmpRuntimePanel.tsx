import { guideText } from "../../../framework/protocol-description.ts";
import { boundedPreview } from "./igmp-config.ts";
import { sampledRemainingMs } from "./igmp-progress.ts";
import {
  currentIgmpOwnedLink,
  igmpForceDescription,
  igmpNativeReportDescription,
  igmpRuntimeIsReady,
  type IgmpRuntime,
} from "./igmp-runtime.ts";

export default function IgmpRuntimePanel({
  runtime: r,
  heartbeatAge,
  sampleElapsed,
  unavailable,
  error,
}: {
  runtime: IgmpRuntime | null;
  heartbeatAge: number;
  sampleElapsed: number;
  unavailable: string;
  error: string;
}) {
  const owned = r ? currentIgmpOwnedLink(r) : null;
  const ready = igmpRuntimeIsReady(r, heartbeatAge);
  const warmup = r
    ? sampledRemainingMs(
        r.testability.remaining_warmup_upper_ms,
        sampleElapsed,
      )
    : null;

  return (
    <section className="panel" aria-label="IGMP 内核成员只读运行态">
      <div className="panel-heading">
        <h2>IGMP 内核成员只读运行态</h2>
        <span className="muted">私有观察器 TCP 18088 · PID 1 /proc 交叉核验</span>
      </div>
      <div className="igmp-runtime-body">
        <p className="field-help">{guideText("igmp.runtime.bounds")}</p>
        {error && (
          <div className="test-error" role="alert">
            {error}
          </div>
        )}
        {!r ? (
          <p className="igmp-runtime-empty" role="status">
            {unavailable}
          </p>
        ) : (
          <div className="igmp-runtime-details">
            <dl>
              <div>
                <dt>本地成员服务</dt>
                <dd>
                  {ready
                    ? "内核成员引用已保持 · 真实接口 / socket / 主循环健康"
                    : "成员引用或主循环时效待确认"}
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
                <dt>Linux 内核来源与版本</dt>
                <dd>
                  {r.kernel.origin}
                  <br />
                  {r.kernel.release}
                </dd>
              </div>
              <div>
                <dt>网络命名空间</dt>
                <dd>
                  device {r.kernel.network_namespace.device} / inode{" "}
                  {r.kernel.network_namespace.inode}
                </dd>
              </div>
              <div>
                <dt>实际接口与地址</dt>
                <dd>
                  {r.interface.name} · ifindex {r.interface.ifindex} ·{" "}
                  {r.interface.primary_ipv4}/{r.interface.prefixlen}
                  <br />
                  {r.interface.mac} · MTU {r.interface.mtu}
                </dd>
              </div>
              <div>
                <dt>actual interface force / all force</dt>
                <dd>
                  接口 {igmpForceDescription(r.parameters.current.interface_force)}
                  <br />
                  all {igmpForceDescription(r.parameters.current.all_force)}
                </dd>
              </div>
              <div>
                <dt>join 时记录 force（接口 / all）</dt>
                <dd>
                  {r.parameters.at_join.interface_force} /{" "}
                  {r.parameters.at_join.all_force}
                </dd>
              </div>
              <div>
                <dt>sysctl igmp_qrv（join / 当前）</dt>
                <dd>
                  {r.parameters.sysctl_qrv_at_join} /{" "}
                  {r.parameters.current.sysctl_qrv}
                </dd>
              </div>
              <div>
                <dt>保守 QRV 上界</dt>
                <dd>
                  {r.parameters.qrv_upper_bound_at_join} ·{" "}
                  {r.parameters.qrv_upper_bound_reason}
                </dd>
              </div>
              <div>
                <dt>未请求 Report 间隔（v2 / v3）</dt>
                <dd>
                  {r.parameters.at_join.v2_unsolicited_interval_ms} /{" "}
                  {r.parameters.at_join.v3_unsolicited_interval_ms} ms →{" "}
                  {r.parameters.current.v2_unsolicited_interval_ms} /{" "}
                  {r.parameters.current.v3_unsolicited_interval_ms} ms
                </dd>
              </div>
              <div>
                <dt>启动暖机上界 / 样本剩余</dt>
                <dd>
                  {(r.parameters.startup_upper_ms / 1000).toFixed(1)} 秒 /{" "}
                  {warmup === null ? "待确认" : `${(warmup / 1000).toFixed(1)} 秒`}
                </dd>
              </div>
              <div>
                <dt>查询因果前置条件</dt>
                <dd>
                  {r.testability.available
                    ? "当前引用与参数前置可用（实际验证仍须预算与链路预检）"
                    : `不可用于查询验收：${r.testability.reason || "来源、引用或参数条件不满足"}`}
                  ；成员服务可仍健康
                </dd>
              </div>
              <div>
                <dt>参数变化 / 其他组播引用</dt>
                <dd>
                  {r.parameters.detected_parameter_changes
                    ? "已检测参数改变"
                    : "未检测参数改变"}{" "}
                  /{" "}
                  {r.membership.other_refs_detected
                    ? "已检测其他或缺失引用"
                    : "未检测其他引用"}
                </dd>
              </div>
              <div>
                <dt>成员 UDP / AF_PACKET 套接字</dt>
                <dd>
                  inode {r.membership.udp_socket_inode} (
                  {r.membership.udp_local_address[0]}:
                  {r.membership.udp_local_address[1]}) /{" "}
                  {r.packet_socket_inode}
                </dd>
              </div>
            </dl>

            {r.link_mode === "owned-vxlan" && (
              <section aria-label="IGMP 专属 VXLAN 实际归属">
                <h3>专属内核 VXLAN 设备归属核验</h3>
                {owned ? (
                  <dl>
                    <div>
                      <dt>回执状态</dt>
                      <dd>ready（{owned.phase}）· 与当前配置匹配</dd>
                    </div>
                    <div>
                      <dt>owner_id / atomic_group</dt>
                      <dd>
                        {owned.ownerId} / {owned.atomicGroup}
                      </dd>
                    </div>
                    <div>
                      <dt>实际接口</dt>
                      <dd>
                        {owned.name} / ifindex {owned.ifindex} /{" "}
                        {owned.primaryIpv4}/{owned.prefixlen} / {owned.mac} ·
                        MTU {owned.mtu}
                      </dd>
                    </div>
                    <div>
                      <dt>实际 alias</dt>
                      <dd>{owned.alias}</dd>
                    </div>
                    <div>
                      <dt>link_sha256</dt>
                      <dd>{owned.linkSha256}</dd>
                    </div>
                  </dl>
                ) : (
                  <p className="test-error">
                    专属 VXLAN 回执缺失或与当前运行命名空间/接口不一致。
                  </p>
                )}
              </section>
            )}

            <h3>内核组成员引用（/proc/net/igmp）</h3>
            <dl>
              {r.membership.groups.map((g) => (
                <div key={g.group}>
                  <dt>{g.group}</dt>
                  <dd>
                    join 年龄 {(g.joined_age_ms / 1000).toFixed(1)} 秒 · 当前内核引用{" "}
                    {g.current_kernel_refs} · join 前已有 {g.preexisting_other_refs} · 其他引用{" "}
                    {g.other_refs}
                  </dd>
                </div>
              ))}
            </dl>
            {warmup !== null && (
              <p className="field-help">
                估算内置验证预算上限（含保守剩余暖机与 10 秒清理控制）：单方法（2 轮）约{" "}
                {((warmup + 34000) / 1000).toFixed(1)} 秒，ALL（4 轮）约{" "}
                {((warmup + 58000) / 1000).toFixed(1)} 秒（客户端总预算上限 90 秒）。
              </p>
            )}

            <h3>捕获与事件计数（当前 boot 累计）</h3>
            <dl>
              <div>
                <dt>incoming Query / native Report outgoing</dt>
                <dd>
                  {r.counters.queries_in} / {r.counters.reports_out}
                </dd>
              </div>
              <div>
                <dt>native v1 / v2 / v3 outgoing</dt>
                <dd>
                  {r.counters.reports_v1_out} / {r.counters.reports_v2_out} /{" "}
                  {r.counters.reports_v3_out}
                </dd>
              </div>
              <div>
                <dt>其他 incoming Report / 忽略 / 捕获拒绝 / 日志丢弃</dt>
                <dd>
                  {r.counters.reports_in} / {r.counters.ignored} /{" "}
                  {r.counters.rejected_capture} / {r.counters.log_dropped}
                </dd>
              </div>
            </dl>

            <h3>最近实际 incoming Query</h3>
            <pre className="igmp-wire">
              {r.last_query
                ? boundedPreview(r.last_query).text
                : "尚无实际 Query 记录，不从成员就绪状态推断请求。"}
            </pre>

            <h3>最近内核原生 Report</h3>
            <p className="field-help">
              {igmpNativeReportDescription(r.last_report)}
            </p>
            <pre className="igmp-wire">
              {r.last_report
                ? boundedPreview(r.last_report).text
                : "尚无实际原生 Report 记录。"}
            </pre>
          </div>
        )}
      </div>
    </section>
  );
}
