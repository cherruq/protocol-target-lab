import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  ipv4ToString,
  parseSubnetCidr,
  type DhcpConfig,
} from "./dhcp-config.ts";

export default function DhcpConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: DhcpConfig;
  onChange: (next: DhcpConfig) => void;
  disabled: boolean;
}) {
  const [numericDrafts, setNumericDrafts] = useState<Record<string, string>>(
    {},
  );

  function numericValue(key: "lease_seconds"): string {
    if (Object.hasOwn(numericDrafts, key)) return numericDrafts[key];
    return Number.isInteger(config[key]) ? String(config[key]) : "";
  }

  function onNumericChange(key: "lease_seconds", raw: string) {
    setNumericDrafts((prev) => ({ ...prev, [key]: raw }));
    const trimmed = raw.trim();
    if (/^-?\d+$/.test(trimmed)) {
      onChange({ ...config, [key]: Number(trimmed) });
    } else {
      onChange({ ...config, [key]: Number.NaN });
    }
  }

  function onNumericBlur(key: "lease_seconds") {
    setNumericDrafts((prev) => {
      if (!Object.hasOwn(prev, key)) return prev;
      const trimmed = prev[key].trim();
      if (!/^-?\d+$/.test(trimmed)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  }

  const parsedSubnet = parseSubnetCidr(config.subnet_cidr);
  const reservedGateway = parsedSubnet
    ? ipv4ToString(parsedSubnet.gateway)
    : null;

  return (
    <div className="dhcp-form-body">
      <p className="field-help">{guideText("dhcp.configuration.schema")}</p>

      <fieldset className="dhcp-fieldset" disabled={disabled}>
        <legend>隔离数据网桥子网与地址池（RFC 1918 · owned-data-l2）</legend>
        <div className="field-row">
          <div className="field">
            <label htmlFor="dhcp-subnet-cidr">隔离网段（subnet_cidr）</label>
            <input
              id="dhcp-subnet-cidr"
              type="text"
              value={config.subnet_cidr}
              onChange={(event) =>
                onChange({ ...config, subnet_cidr: event.target.value })
              }
            />
            <span className="field-help">
              RFC 1918 /24～/28 网络地址
              {reservedGateway
                ? `（网桥保留网关 ${reservedGateway}）`
                : "（默认 10.240.67.0/24）"}
            </span>
          </div>

          <div className="field">
            <label htmlFor="dhcp-server-ip">DHCP 服务端 IP（server_ip）</label>
            <input
              id="dhcp-server-ip"
              type="text"
              value={config.server_ip}
              onChange={(event) =>
                onChange({ ...config, server_ip: event.target.value })
              }
            />
            <span className="field-help">
              网段内可用主机，作为服务端绑定 IP 与 Option 54（Server ID）
            </span>
          </div>
        </div>

        <div className="field-row">
          <div className="field">
            <label htmlFor="dhcp-pool-start">地址池起始（pool_start）</label>
            <input
              id="dhcp-pool-start"
              type="text"
              value={config.pool_start}
              onChange={(event) =>
                onChange({ ...config, pool_start: event.target.value })
              }
            />
            <span className="field-help">须位于子网内且不包含网关与 server_ip</span>
          </div>

          <div className="field">
            <label htmlFor="dhcp-pool-end">地址池结束（pool_end）</label>
            <input
              id="dhcp-pool-end"
              type="text"
              value={config.pool_end}
              onChange={(event) =>
                onChange({ ...config, pool_end: event.target.value })
              }
            />
            <span className="field-help">单池容量上限 200 个地址</span>
          </div>
        </div>

        <div className="field">
          <label htmlFor="dhcp-lease-seconds">租约时长（lease_seconds，秒）</label>
          <input
            id="dhcp-lease-seconds"
            type="text"
            inputMode="numeric"
            value={numericValue("lease_seconds")}
            onChange={(event) =>
              onNumericChange("lease_seconds", event.target.value)
            }
            onBlur={() => onNumericBlur("lease_seconds")}
          />
          <span className="field-help">
            整数范围 120～86400 秒（dnsmasq 最小租期 120 秒，写入 Option 51）
          </span>
        </div>
      </fieldset>

      <fieldset className="dhcp-fieldset" disabled={disabled}>
        <legend>RFC 2132 下发选项（留空则显式省略）</legend>
        <div className="field-row">
          <div className="field">
            <label htmlFor="dhcp-router-ip">默认网关（router_ip · Option 3）</label>
            <input
              id="dhcp-router-ip"
              type="text"
              placeholder="留空则不下发 Option 3"
              value={config.router_ip}
              onChange={(event) =>
                onChange({ ...config, router_ip: event.target.value })
              }
            />
            <span className="field-help">单播 IPv4 或留空以显式省略 Option 3</span>
          </div>

          <div className="field">
            <label htmlFor="dhcp-dns-server-ip">DNS 服务器（dns_server_ip · Option 6）</label>
            <input
              id="dhcp-dns-server-ip"
              type="text"
              placeholder="留空则不下发 Option 6"
              value={config.dns_server_ip}
              onChange={(event) =>
                onChange({ ...config, dns_server_ip: event.target.value })
              }
            />
            <span className="field-help">单播 IPv4 或留空以显式省略 Option 6</span>
          </div>
        </div>

        <div className="field">
          <label htmlFor="dhcp-domain-name">搜索域名（domain_name · Option 15）</label>
          <input
            id="dhcp-domain-name"
            type="text"
            placeholder="留空则不下发 Option 15"
            value={config.domain_name}
            onChange={(event) =>
              onChange({ ...config, domain_name: event.target.value })
            }
          />
          <span className="field-help">1～128 字节 ASCII DNS 域名，留空则省略 Option 15</span>
        </div>
      </fieldset>

      <fieldset className="dhcp-fieldset" disabled={disabled}>
        <legend>权威行为与验证对端 MAC</legend>
        <label className="dhcp-checkbox">
          <input
            id="dhcp-authoritative"
            type="checkbox"
            checked={config.authoritative}
            onChange={(event) =>
              onChange({ ...config, authoritative: event.target.checked })
            }
          />
          <span>
            权威 DHCP 模式（authoritative · 启用 dnsmasq dhcp-authoritative，对越界请求回复 DHCPNAK）
          </span>
        </label>

        <div className="field dhcp-peer-field">
          <label htmlFor="dhcp-peer-mac">内置验证对端 MAC（test_peer_mac）</label>
          <input
            id="dhcp-peer-mac"
            type="text"
            value={config.test_peer_mac}
            onChange={(event) =>
              onChange({ ...config, test_peer_mac: event.target.value })
            }
          />
          <span className="field-help">一次性验证对端在 data 网桥上的非零单播 MAC</span>
        </div>
      </fieldset>
    </div>
  );
}
