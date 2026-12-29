import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import { quoteShellCommand, type RipSpec } from "./rip-config.ts";

export type RipConnectionInfo = {
  transport?: string;
  port?: number;
  rip_version?: number;
  rfc?: string;
  mode?: string;
  link_mode?: string;
  subnet_cidr?: string;
  gateway_ip?: string;
  router_ip?: string;
  peer_ip?: string;
  router_id?: string;
  observer_port?: number;
  auth_mode?: string;
  auth_configured?: boolean;
  access?: {
    available?: boolean;
    reason?: string;
    data_network?: {
      id?: string;
      name?: string;
      subnet_cidr?: string;
      gateway_ip?: string;
      bridge?: {
        name?: string;
        mac?: string;
      };
    };
    management_network?: { id?: string; name?: string };
    host_veth?: { name?: string; mac?: string };
  };
  tool_commands?: Array<{ label: string; argv: string[] }>;
  commands?: string[];
  notes?: string[];
};

export default function RipConnectionHelp({
  spec,
  connection,
  error,
}: {
  spec: RipSpec;
  connection: RipConnectionInfo | null;
  error: string;
}) {
  const [copied, setCopied] = useState("");

  function copy(text: string) {
    if (!navigator.clipboard) return;
    void navigator.clipboard.writeText(text).then(() => {
      setCopied(text);
      window.setTimeout(() => setCopied(""), 1500);
    });
  }

  return (
    <section
      className="panel"
      aria-label={`${spec.displayName} 隔离二层接入与工具命令`}
    >
      <div className="panel-heading">
        <h2>隔离二层接入与 CLI</h2>
        <span className="muted">
          UDP 520 · owned-data-l2 · {spec.rfcLabel}
        </span>
      </div>
      <div className="rip-connection-body">
        <p className="field-help">{guideText("rip.common.connection")}</p>
        {error && (
          <div className="test-error" role="alert">
            读取接入信息失败：{error}
          </div>
        )}
        {connection?.access?.available ? (
          <div className="rip-binding-note">
            <strong>当前隔离数据网桥（不触及宿主机局域网与内核路由表）</strong>
            <div>
              Data 网络：<code>{connection.access.data_network?.name}</code>
              （网桥{" "}
              <code>{connection.access.data_network?.bridge?.name}</code> · 网段{" "}
              <code>{connection.access.data_network?.subnet_cidr}</code> · 网关{" "}
              <code>{connection.access.data_network?.gateway_ip}</code>）
            </div>
            {connection.access.host_veth?.name && (
              <div>
                宿主机侧 veth：<code>{connection.access.host_veth.name}</code>（
                <code>{connection.access.host_veth.mac}</code>）
              </div>
            )}
          </div>
        ) : (
          <p className="field-help">
            {connection?.access?.reason ||
              `启动 ${spec.displayName} 后可查看实时隔离数据网桥 ID 与外部工具接入命令。`}
          </p>
        )}

        {connection?.tool_commands && connection.tool_commands.length > 0 && (
          <>
            <h3 className="rip-section-subtitle">外部工具接入 data 网桥</h3>
            {connection.tool_commands.map((item) => {
              const text = quoteShellCommand(item.argv);
              return (
                <div key={item.label} className="rip-command-row">
                  <code>{text}</code>
                  <button
                    type="button"
                    className="button"
                    onClick={() => copy(text)}
                  >
                    {copied === text ? "已复制" : "复制"}
                  </button>
                </div>
              );
            })}
          </>
        )}

        {connection?.commands && connection.commands.length > 0 && (
          <>
            <h3 className="rip-section-subtitle">常用 CLI 命令</h3>
            {connection.commands.map((cmd) => (
              <div key={cmd} className="rip-command-row">
                <code>{cmd}</code>
                <button
                  type="button"
                  className="button"
                  onClick={() => copy(cmd)}
                >
                  {copied === cmd ? "已复制" : "复制"}
                </button>
              </div>
            ))}
          </>
        )}
      </div>
    </section>
  );
}
