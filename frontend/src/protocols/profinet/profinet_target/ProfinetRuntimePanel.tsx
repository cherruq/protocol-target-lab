import { guideText } from "../../../framework/protocol-description.ts";
import { boundedPreview } from "./profinet-config.ts";
import {
  profinetAllLocalReady,
  profinetNativeText,
  type ProfinetInterface,
  type ProfinetRuntime,
} from "./profinet-runtime.ts";

function interfaceText(i: ProfinetInterface | null) {
  return i
    ? `${i.name} · ifindex ${i.ifindex} / iflink ${i.iflink} · ${i.mac} · MTU ${i.mtu} · ${
        i.ipv4.length
          ? i.ipv4.map((a) => `${a.address}/${a.prefixlen}`).join(", ")
          : "当前无 IPv4"
      } · ${i.namespace}`
    : "真实接口尚未提供";
}

export default function ProfinetRuntimePanel({
  runtime: r,
  workerAge,
  nativeAge,
  unavailable,
  error,
}: {
  runtime: ProfinetRuntime | null;
  workerAge: number;
  nativeAge: number;
  unavailable: string;
  error: string;
}) {
  const ready = profinetAllLocalReady(r, workerAge, nativeAge);

  return (
    <section className="panel" aria-label="PROFINET 三节点只读运行态">
      <div className="panel-heading">
        <h2>三节点只读运行态</h2>
        <span className="muted">私有观察 TCP 18087 · 分层实时采样</span>
      </div>
      <div className="profinet-runtime-body">
        <p className="field-help">{guideText("profinet.runtime.bounds")}</p>
        {error && (
          <div className="test-error" role="alert">
            {error}
          </div>
        )}
        {!r ? (
          <p className="profinet-runtime-empty" role="status">
            {unavailable}
          </p>
        ) : (
          <div className="profinet-runtime-details">
            <dl>
              <div>
                <dt>本地三节点状态</dt>
                <dd>
                  {ready
                    ? "三个节点、原生心跳与主循环均已就绪"
                    : "部分节点、native tick 或主循环时效待确认"}
                </dd>
              </div>
              <div>
                <dt>主循环 / 原生心跳延迟</dt>
                <dd>
                  {Number.isFinite(workerAge)
                    ? `${Math.ceil(workerAge)} ms`
                    : "未知"}{" "}
                  /{" "}
                  {Number.isFinite(nativeAge)
                    ? `${Math.ceil(nativeAge)} ms`
                    : "未知"}
                </dd>
              </div>
              {(["management", "data", "ptcp_n", "ptcp_f"] as const).map(
                (k) => (
                  <div key={k}>
                    <dt>实际 {k} 接口</dt>
                    <dd>{interfaceText(r.interfaces[k])}</dd>
                  </div>
                ),
              )}
            </dl>

            <section aria-label="DCP 原生当前值与 OS 应用">
              <h3>原生 DCP（p-net 0.2.0）当前内存与实际 OS 应用</h3>
              <dl>
                <div>
                  <dt>原生进程状态</dt>
                  <dd>
                    {r.components.dcp?.ready ? "ready" : "未确认 ready"} · PID{" "}
                    {r.components.dcp?.pid ?? "未知"} / start_ticks{" "}
                    {r.components.dcp?.start_ticks ?? "未知"} ·{" "}
                    {r.components.dcp?.version ?? "未知"}
                  </dd>
                </div>
                <div>
                  <dt>原生 current 内存值</dt>
                  <dd>{profinetNativeText(r.components.dcp?.current)}</dd>
                </div>
                <div>
                  <dt>原生 nonvolatile 内存值</dt>
                  <dd>{profinetNativeText(r.components.dcp?.nonvolatile)}</dd>
                </div>
                <div>
                  <dt>快照稳定性</dt>
                  <dd>
                    {r.components.dcp?.snapshot_stable === true
                      ? "重复稳定采样（非第三方 RX 线程事务锁）"
                      : r.components.dcp?.snapshot_stable === false
                        ? "样本尚不稳定"
                        : "未知"}
                  </dd>
                </div>
                <div>
                  <dt>实际数据接口 OS 应用</dt>
                  <dd>
                    {r.network_apply === null
                      ? "尚未观察，不从 ACK 或 Get 值推断"
                      : r.network_apply.confirmed &&
                          r.network_apply.management_unchanged === true
                        ? "数据接口 IPv4 / 路由已核验，management 未变动"
                        : `未确认 / 分歧：${r.network_apply.phase}；${r.network_apply.error || "请核对实际 IP、路由与 callback 账本"}`}
                  </dd>
                </div>
              </dl>
              {r.network_apply && (
                <details open={Boolean(r.network_apply.error)}>
                  <summary>查看数据接口 OS 应用明细</summary>
                  <pre className="profinet-wire">
                    {boundedPreview(r.network_apply).text}
                  </pre>
                </details>
              )}
              <details>
                <summary>查看原生构建版本、哈希与出厂只读属性</summary>
                <pre className="profinet-wire">
                  {
                    boundedPreview({
                      version: r.components.dcp?.version,
                      commit: r.components.dcp?.commit,
                      binary_sha256: r.components.dcp?.native_binary_sha256,
                      factory: r.components.dcp?.factory,
                    }).text
                  }
                </pre>
              </details>
            </section>

            <section aria-label="PROFINET 原生持久存储">
              <h3>原生持久存储卷</h3>
              {r.storage === null ? (
                <p className="field-help">存储检验样本尚未就绪。</p>
              ) : (
                <>
                  <p className="field-help">
                    写入锁：{r.storage.writer_locked ? "独占已持有" : "未锁定"} ·
                    初始化标记：{r.storage.initialized ? "已落盘" : "待初始化"} ·
                    ABI 校验：{r.storage.validation} · NV 与磁盘一致：
                    {r.storage.native_nonvolatile_matches_saved === true
                      ? "一致"
                      : r.storage.native_nonvolatile_matches_saved === false
                        ? "不一致（原生异步保存中或存在分歧）"
                        : "未知"}
                  </p>
                  {r.storage.error && (
                    <div className="test-error">{r.storage.error}</div>
                  )}
                  <details>
                    <summary>查看原生存储文件清单与校验摘要</summary>
                    <pre className="profinet-wire">
                      {boundedPreview(r.storage).text}
                    </pre>
                  </details>
                </>
              )}
            </section>

            {(["ptcp_n", "ptcp_f"] as const).map((k) => {
              const node = r.components[k];
              return (
                <section
                  key={k}
                  aria-label={
                    k === "ptcp_n" ? "PTCP-N 实际处理" : "PTCP-F 实际处理"
                  }
                >
                  <h3>
                    {k === "ptcp_n"
                      ? "PTCP-N（Delay FF43 无 FollowUp）"
                      : "PTCP-F（Delay FF41 + FF42 带 FollowUp）"}
                  </h3>
                  <p className="field-help">
                    状态：{node?.ready ? "就绪" : "未就绪"} · 模式：
                    {node?.mode ?? "未知"} · 场景：{node?.scenario ?? "未知"} ·
                    待配对 Sync：{node?.pending ?? "未知"} · 套接字 inode：
                    {node?.packet_socket_inode ?? "未知"}
                  </p>
                  <pre className="profinet-wire">
                    {node?.counters
                      ? boundedPreview(node.counters).text
                      : "计数未提供，不补 0"}
                  </pre>
                  <details>
                    <summary>查看过滤器、最近请求与最近输出</summary>
                    <pre className="profinet-wire">
                      {
                        boundedPreview({
                          packet_filter: node?.packet_filter,
                          last_request: node?.last_request,
                          last_output: node?.last_output,
                        }).text
                      }
                    </pre>
                  </details>
                </section>
              );
            })}

            <section aria-label="PROFINET 软件 LED 与被动捕获">
              <h3>软件 LED 信号回调与被动 Tap 捕获</h3>
              <p className="field-help">
                当前软件信号灯状态：
                {r.signal?.state === true
                  ? "亮（true）"
                  : r.signal?.state === false
                    ? "灭（false）"
                    : "未触发"}{" "}
                · 累计切换次数：{r.signal?.transitions ?? "未知"}（仅软件回调，不代表物理
                LED）
              </p>
              <details>
                <summary>查看软件信号历史与被动捕获计数</summary>
                <pre className="profinet-wire">
                  {
                    boundedPreview({ signal: r.signal, capture: r.capture })
                      .text
                  }
                </pre>
              </details>
            </section>

            <details>
              <summary>源身份（只读）</summary>
              <pre className="profinet-wire">
                {
                  boundedPreview({
                    boot_id: r.boot_id,
                    runtime_id: r.runtime_id,
                    config_sha256: r.config_sha256,
                    next_event_id: r.next_event_id,
                    cache_evictions: r.cache_evictions,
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
