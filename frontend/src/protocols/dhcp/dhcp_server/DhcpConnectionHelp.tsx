import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import { quoteShellCommand } from "./dhcp-config.ts";

export type DhcpConnectionInfo = {
  transport?: string;
  server_port?: number;
  client_port?: number;
  link_mode?: string;
  subnet_cidr?: string;
  subnet_mask?: string;
  gateway_ip?: string;
  server_ip?: string;
  pool_start?: string;
  pool_end?: string;
  lease_seconds?: number;
  authoritative?: boolean;
  test_peer_mac?: string;
  observer_port?: number;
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

export default function DhcpConnectionHelp({
  connection,
  error,
}: {
  connection: DhcpConnectionInfo | null;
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
    <section className="panel" aria-label="DHCP 隔离二层接入与工具命令">
      <div className="panel-heading">
        <h2>隔离二层接入与 CLI</h2>
        <span className="muted">UDP 67/68 · owned-data-l2 · 纯 DHCPv4</span>
      </div>
      <div className="dhcp-connection-body">
        <p className="field-help">{guideText("dhcp.connection.access")}</p>
        {error && (
          <div className="test-error" role="alert">
            读取接入信息失败：{error}
          </div>
        )}
        {connection?.access?.available ? (
          <div className="dhcp-binding-note">
            <strong>当前隔离数据网桥（不触及宿主机局域网）</strong>
            <div>
              Data 网络：<code>{connection.access.data_network?.name}</code>（网桥{" "}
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
              "启动 DHCP Server 后可查看实时隔离数据网桥 ID 与外部工具接入命令。"}
          </p>
        )}

        {connection?.tool_commands && connection.tool_commands.length > 0 && (
          <>
            <h3 className="dhcp-section-subtitle">外部工具接入 data 网桥</h3>
            {connection.tool_commands.map((item) => {
              const text = quoteShellCommand(item.argv);
              return (
                <div key={item.label} className="dhcp-command-row">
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
            <h3 className="dhcp-section-subtitle">常用 CLI 命令</h3>
            {connection.commands.map((cmd) => (
              <div key={cmd} className="dhcp-command-row">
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
