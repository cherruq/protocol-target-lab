import CommandList from "../../../shared/CommandList";
import { quoteShellCommand } from "./mpls-config.ts";

export type MplsConnectionInfo = {
  transport?: string;
  role?: string;
  link_mode?: string;
  image?: string;
  commands?: string[];
  client_execution?: {
    role?: string;
    bridge?: string;
    host?: string;
    observer?: string;
  };
  external_peer?: {
    argv?: string[];
    observer_forward?: string[];
    requires?: string[];
    notes?: string[];
  } | null;
  notes?: string[];
};

export default function MplsConnectionHelp({
  connection,
  error,
}: {
  connection: MplsConnectionInfo | null;
  error: string;
}) {
  const renderCommandGroup = (
    entries: Array<{ label: string; argv: unknown }>,
  ) => {
    const valid: Array<{ label: string; command: string }> = [];
    const missing: string[] = [];
    for (const entry of entries) {
      const text = quoteShellCommand(entry.argv);
      if (text) {
        valid.push({ label: entry.label, command: text });
      } else {
        missing.push(entry.label);
      }
    }
    return (
      <>
        {valid.length > 0 && <CommandList commands={valid} />}
        {missing.map((label) => (
          <p className="muted" key={label}>
            {label}：当前命令模板不可用。
          </p>
        ))}
      </>
    );
  };

  const external = connection?.external_peer;

  return (
    <section className="panel" aria-labelledby="mpls-connection-heading">
      <div className="panel-heading">
        <h2 id="mpls-connection-heading">MPLS 二层接入、私有观察器与外部模板</h2>
        {connection?.link_mode && (
          <span className="muted">链路：{connection.link_mode}</span>
        )}
      </div>
      <div className="mpls-connection-body">
        {error && (
          <p className="inline-error" role="alert">
            无法读取接入信息：{error}
          </p>
        )}
        {!connection && !error && (
          <p className="muted">正在读取接入信息…</p>
        )}
        {connection && (
          <>
            {connection.client_execution && (
              <div className="mpls-runtime-details">
                <dl>
                  {(
                    [
                      ["role", "对端角色"],
                      ["bridge", "受管内部桥模式"],
                      ["host", "宿主机接口模式"],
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
                <h3 className="mpls-section-subtitle">常用 CLI 命令</h3>
                <CommandList commands={connection.commands} />
              </>
            )}

            {external ? (
              <>
                <h3 className="mpls-section-subtitle">
                  外部同镜像二层客户端模板（手动执行）
                </h3>
                <p className="field-help">
                  Web 不会自动 SSH 到对端。先从运行态获取真实镜像 ID、boot_id、runtime_id
                  并替换所有占位符，再在对端主机执行：
                </p>
                {external.requires?.length ? (
                  <ul className="mpls-notes">
                    {external.requires.map((n, i) => (
                      <li key={i}>{n}</li>
                    ))}
                  </ul>
                ) : null}
                {renderCommandGroup([
                  { label: "观察器转发命令", argv: external.observer_forward },
                  { label: "外部客户端命令", argv: external.argv },
                ])}
                {external.notes?.length ? (
                  <ul className="mpls-notes">
                    {external.notes.map((n, i) => (
                      <li key={i}>{n}</li>
                    ))}
                  </ul>
                ) : null}
              </>
            ) : (
              <p className="field-help">
                当前为 docker-bridge 隔离内部桥模式，内置一次性同镜像对端可直接挂载同一受管内部桥完成验证。
              </p>
            )}

            {connection.notes && connection.notes.length > 0 && (
              <ul className="mpls-notes">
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
