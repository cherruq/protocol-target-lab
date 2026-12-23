import { useState } from "react";
import { boundedPreview, quoteShellCommand } from "./igmp-config.ts";

export type IgmpConnectionInfo = {
  transport?: string;
  role?: string;
  link_mode?: string;
  groups?: string[];
  image?: string;
  commands?: string[];
  client_execution?: {
    role?: string;
    bridge?: string;
    host?: string;
    owned_vxlan?: string;
    observer?: string;
  };
  external_peer?: {
    argv?: string[];
    observer_forward?: string[];
    requires?: string[];
    notes?: string[];
  } | null;
  peer_helper?: {
    spec: Record<string, unknown>;
    start_argv: string[];
    status_argv: string[];
    stop_argv: string[];
    requires: string[];
    notes: string[];
  } | null;
  notes?: string[];
};

export default function IgmpConnectionHelp({
  connection,
  error,
}: {
  connection: IgmpConnectionInfo | null;
  error: string;
}) {
  const [copied, setCopied] = useState("");

  async function copyText(text: string, label: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(`已复制：${label}`);
    } catch {
      setCopied(`请手动复制：${label}`);
    }
  }

  const commandRow = (argv: unknown, label: string) => {
    const text = quoteShellCommand(argv);
    return (
      <div className="igmp-command-row" key={label}>
        {text ? (
          <>
            <code>{text}</code>
            <button
              type="button"
              className="button"
              onClick={() => void copyText(text, label)}
            >
              {label}
            </button>
          </>
        ) : (
          <p className="muted">当前命令模板不可用。</p>
        )}
      </div>
    );
  };

  const external = connection?.external_peer;
  const helper = connection?.peer_helper;

  return (
    <section className="panel" aria-labelledby="igmp-connection-heading">
      <div className="panel-heading">
        <h2 id="igmp-connection-heading">IGMP 接入、私有观察器与外部模板</h2>
        {connection?.link_mode && (
          <span className="muted">链路：{connection.link_mode}</span>
        )}
      </div>
      <div className="igmp-connection-body">
        {error && (
          <p className="inline-error" role="alert">
            无法读取接入信息：{error}
          </p>
        )}
        {copied && (
          <p className="field-help" role="status">
            {copied}
          </p>
        )}
        {!connection && !error && (
          <p className="muted">正在读取接入信息…</p>
        )}
        {connection && (
          <>
            {connection.client_execution && (
              <div className="igmp-runtime-details">
                <dl>
                  {(
                    [
                      ["role", "查询端角色"],
                      ["bridge", "受管内部桥模式"],
                      ["host", "宿主机接口模式"],
                      ["owned_vxlan", "专属 VXLAN 模式"],
                      ["observer", "私有只读观察器"],
                    ] as const
                  ).map(([key, label]) => {
                    const value = connection.client_execution?.[key];
                    return typeof value === "string" ? (
                      <div key={key}>
                        <dt>{label}</dt>
                        <dd>{value}</dd>
                      </div>
                    ) : null;
                  })}
                </dl>
              </div>
            )}

            {connection.commands && connection.commands.length > 0 && (
              <>
                <h3 className="igmp-section-subtitle">常用 CLI 命令</h3>
                {connection.commands.map((cmd, idx) => (
                  <div className="igmp-command-row" key={idx}>
                    <code>{cmd}</code>
                    <button
                      type="button"
                      className="button"
                      onClick={() => void copyText(cmd, `CLI 命令 ${idx + 1}`)}
                    >
                      复制
                    </button>
                  </div>
                ))}
              </>
            )}

            {helper && (
              <>
                <h3 className="igmp-section-subtitle">
                  对端专属 VXLAN Helper 命令模板
                </h3>
                <p className="field-help">
                  在目标对端主机以 root 手动执行，先替换{" "}
                  <code>&lt;peer-underlay-interface&gt;</code> 为对端真实底层以太网接口名。
                </p>
                {helper.requires?.length ? (
                  <ul className="igmp-notes">
                    {helper.requires.map((n, i) => (
                      <li key={i}>{n}</li>
                    ))}
                  </ul>
                ) : null}
                <details>
                  <summary>查看对端 Helper JSON 规格</summary>
                  <pre className="igmp-wire">
                    {boundedPreview(helper.spec).text}
                  </pre>
                </details>
                {commandRow(helper.start_argv, "复制 Helper 启动命令")}
                {commandRow(helper.status_argv, "复制 Helper 状态命令")}
                {commandRow(helper.stop_argv, "复制 Helper 停止命令")}
                {helper.notes?.length ? (
                  <ul className="igmp-notes">
                    {helper.notes.map((n, i) => (
                      <li key={i}>{n}</li>
                    ))}
                  </ul>
                ) : null}
              </>
            )}

            {external ? (
              <>
                <h3 className="igmp-section-subtitle">
                  外部同镜像查询客户端模板（手动执行）
                </h3>
                <p className="field-help">
                  Web 不会自动 SSH 到对端。按当前运行态替换占位符后，在对应节点运行只读观察转发与查询命令：
                </p>
                {external.requires?.length ? (
                  <ul className="igmp-notes">
                    {external.requires.map((n, i) => (
                      <li key={i}>{n}</li>
                    ))}
                  </ul>
                ) : null}
                {commandRow(external.observer_forward, "复制观察器转发命令")}
                {commandRow(external.argv, "复制外部查询命令")}
                {external.notes?.length ? (
                  <ul className="igmp-notes">
                    {external.notes.map((n, i) => (
                      <li key={i}>{n}</li>
                    ))}
                  </ul>
                ) : null}
              </>
            ) : (
              <p className="field-help">
                当前为 docker-bridge 隔离内部桥模式，内置一次性查询端可直接挂载至同一受管内部桥完成验证。
              </p>
            )}

            {connection.notes && connection.notes.length > 0 && (
              <ul className="igmp-notes">
                {connection.notes.map((n, i) => (
                  <li key={i}>{n}</li>
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    </section>
  );
}
