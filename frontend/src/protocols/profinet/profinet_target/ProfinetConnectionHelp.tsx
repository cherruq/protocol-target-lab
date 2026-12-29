import { guideText } from "../../../framework/protocol-description.ts";
import CommandList from "../../../shared/CommandList";
import { boundedPreview, quoteShellCommand } from "./profinet-config.ts";

export type ProfinetConnectionInfo = {
  notes?: string[];
  image?: string | null;
  commands?: string[];
  access?: {
    available: boolean;
    reason?: string;
    data_network?: Record<string, unknown>;
    management_network?: Record<string, unknown>;
    source_container_id?: string;
    source_endpoint_id?: string;
    host_veth?: Record<string, unknown>;
    native_volume?: string;
  };
  nodes?: Record<string, unknown>;
  external_peer?: {
    argv: string[];
    requires?: string[];
    notes?: string[];
  } | null;
  tool_commands?: { label: string; argv: string[] }[];
};

export default function ProfinetConnectionHelp({
  connection,
  error,
}: {
  connection: ProfinetConnectionInfo | null;
  error: string;
}) {
  const renderCommandGroup = (
    entries: Array<{ label: string; argv: unknown }>,
  ) => {
    const valid: Array<{ label: string; command: string }> = [];
    const missing: string[] = [];
    for (const entry of entries) {
      const quoted = quoteShellCommand(entry.argv);
      if (quoted) {
        valid.push({ label: entry.label, command: quoted });
      } else {
        missing.push(entry.label);
      }
    }
    return (
      <>
        {valid.length > 0 && <CommandList commands={valid} />}
        {missing.map((label) => (
          <p key={label} className="field-help">
            {label}：命令参数暂不可用，请核对管理服务状态。
          </p>
        ))}
      </>
    );
  };

  const external = connection?.external_peer ?? null;

  return (
    <section
      className="panel"
      aria-labelledby="profinet-connection-heading"
    >
      <div className="panel-heading">
        <h2 id="profinet-connection-heading">二层接入与外部工具命令</h2>
        <span className="muted">owned-data-l2 · 私有观察 TCP 18087</span>
      </div>
      <div className="profinet-connection-body">
        <p className="field-help">{guideText("profinet.connection.access")}</p>
        {error && (
          <div className="test-error" role="alert">
            无法读取接入信息：{error}
          </div>
        )}

        {connection?.access?.available ? (
          <>
            <h3 className="profinet-section-subtitle">当前已核验的私有双网段与宿主 veth</h3>
            <pre className="profinet-wire">
              {boundedPreview(connection.access).text}
            </pre>
          </>
        ) : (
          <p className="field-help">
            实时二层接入详情待确认：{connection?.access?.reason || "服务未运行，启动并就绪后可获取实际网络 ID 与 host veth。"}
          </p>
        )}

        {external && (
          <>
            <h3 className="profinet-section-subtitle">
              宿主机同镜像外部验证命令（host-veth · 仅 NET_RAW）
            </h3>
            {external.requires?.length ? (
              <ul className="profinet-notes">
                {external.requires.map((item, idx) => (
                  <li key={idx}>{item}</li>
                ))}
              </ul>
            ) : null}
            {renderCommandGroup([
              { label: "外部验证命令", argv: external.argv },
            ])}
            {external.notes?.length ? (
              <ul className="profinet-notes">
                {external.notes.map((item, idx) => (
                  <li key={idx}>{item}</li>
                ))}
              </ul>
            ) : null}
          </>
        )}

        {connection?.tool_commands?.length ? (
          <>
            <h3 className="profinet-section-subtitle">接入数据网段的外部协议工具模板</h3>
            {renderCommandGroup(connection.tool_commands)}
          </>
        ) : null}

        {connection?.commands?.length ? (
          <>
            <h3 className="profinet-section-subtitle">CLI 快捷命令</h3>
            <CommandList commands={connection.commands} />
          </>
        ) : null}

        {connection?.nodes && (
          <details>
            <summary>查看当前目标三节点配置摘要</summary>
            <pre className="profinet-wire">
              {boundedPreview(connection.nodes).text}
            </pre>
          </details>
        )}

        {connection?.notes?.length ? (
          <ul className="profinet-notes">
            {connection.notes.map((note, idx) => (
              <li key={idx}>{note}</li>
            ))}
          </ul>
        ) : null}
      </div>
    </section>
  );
}
