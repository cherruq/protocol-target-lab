import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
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
  const [copiedKey, setCopiedKey] = useState("");
  const [copyError, setCopyError] = useState("");

  async function copy(text: string, key: string) {
    setCopyError("");
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => {
        setCopiedKey((current) => (current === key ? "" : current));
      }, 1500);
    } catch {
      setCopyError("无法访问剪贴板，请手动选中命令复制。");
    }
  }

  const commandRow = (argv: unknown, label: string, key: string) => {
    const quoted = quoteShellCommand(argv);
    if (!quoted) {
      return (
        <p key={key} className="field-help">
          命令参数暂不可用，请核对管理服务状态。
        </p>
      );
    }
    return (
      <div className="profinet-command-row" key={key}>
        <code>{quoted}</code>
        <button
          type="button"
          className="button"
          onClick={() => void copy(quoted, key)}
        >
          {copiedKey === key ? "已复制" : label}
        </button>
      </div>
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
        {copyError && (
          <div className="test-error" role="alert">
            {copyError}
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
            {commandRow(external.argv, "复制外部验证命令", "external-peer")}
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
            {connection.tool_commands.map((item, idx) =>
              commandRow(item.argv, `复制：${item.label}`, `tool-${idx}`),
            )}
          </>
        ) : null}

        {connection?.commands?.length ? (
          <>
            <h3 className="profinet-section-subtitle">CLI 快捷命令</h3>
            {connection.commands.map((cmd, idx) => (
              <div className="profinet-command-row" key={`cli-${idx}`}>
                <code>{cmd}</code>
                <button
                  type="button"
                  className="button"
                  onClick={() => void copy(cmd, `cli-${idx}`)}
                >
                  {copiedKey === `cli-${idx}` ? "已复制" : "复制"}
                </button>
              </div>
            ))}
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
