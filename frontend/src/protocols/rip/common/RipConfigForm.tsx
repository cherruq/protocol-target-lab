import { useState } from "react";
import { guideText } from "../../../framework/protocol-description.ts";
import {
  ipv4ToString,
  normalizeAuthModeChange,
  parseSubnetCidr,
  type RipConfig,
  type RipSpec,
} from "./rip-config.ts";

type NumericField = "update_time" | "timeout_time";

export default function RipConfigForm({
  spec,
  config,
  savedAuthPassword,
  onChange,
  disabled,
}: {
  spec: RipSpec;
  config: RipConfig;
  savedAuthPassword?: string;
  onChange: (next: RipConfig) => void;
  disabled: boolean;
}) {
  const [numericDrafts, setNumericDrafts] = useState<Record<string, string>>(
    {},
  );
  const [routesDraft, setRoutesDraft] = useState<string | null>(null);

  function numericValue(key: NumericField): string {
    if (Object.hasOwn(numericDrafts, key)) return numericDrafts[key];
    return Number.isInteger(config[key]) ? String(config[key]) : "";
  }

  function onNumericChange(key: NumericField, raw: string) {
    setNumericDrafts((prev) => ({ ...prev, [key]: raw }));
    const trimmed = raw.trim();
    if (/^-?\d+$/.test(trimmed)) {
      onChange({ ...config, [key]: Number(trimmed) });
    } else {
      onChange({ ...config, [key]: Number.NaN });
    }
  }

  function onNumericBlur(key: NumericField) {
    setNumericDrafts((prev) => {
      if (!Object.hasOwn(prev, key)) return prev;
      const trimmed = prev[key].trim();
      if (!/^-?\d+$/.test(trimmed)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  }

  const routesText =
    routesDraft !== null ? routesDraft : config.advertised_routes.join("\n");

  function onRoutesChange(raw: string) {
    setRoutesDraft(raw);
    const lines = raw
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter((line) => line.length > 0);
    onChange({ ...config, advertised_routes: lines });
  }

  function onRoutesBlur() {
    setRoutesDraft(null);
  }

  const parsedSubnet = parseSubnetCidr(config.subnet_cidr);
  const reservedGateway = parsedSubnet
    ? ipv4ToString(parsedSubnet.gateway)
    : null;
  const idPrefix = `rip-v${spec.ripVersion}`;

  return (
    <div className="rip-form-body">
      <p className="field-help">{guideText(spec.configGuideId)}</p>

      <fieldset className="rip-fieldset" disabled={disabled}>
        <legend>隔离数据网桥与路由器身份（RFC 1918 · owned-data-l2）</legend>
        <div className="field-row">
          <div className="field">
            <label htmlFor={`${idPrefix}-subnet-cidr`}>
              隔离网段（subnet_cidr）
            </label>
            <input
              id={`${idPrefix}-subnet-cidr`}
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
                : ""}
            </span>
          </div>

          <div className="field">
            <label htmlFor={`${idPrefix}-router-ip`}>
              路由器数据口 IP（router_ip）
            </label>
            <input
              id={`${idPrefix}-router-ip`}
              type="text"
              value={config.router_ip}
              onChange={(event) =>
                onChange({ ...config, router_ip: event.target.value })
              }
            />
            <span className="field-help">
              网段内可用主机（≠ 网关），BIRD 在该接口监听 UDP 520
            </span>
          </div>
        </div>

        <div className="field-row">
          <div className="field">
            <label htmlFor={`${idPrefix}-peer-ip`}>
              内置验证对端 IP（peer_ip）
            </label>
            <input
              id={`${idPrefix}-peer-ip`}
              type="text"
              value={config.peer_ip}
              onChange={(event) =>
                onChange({ ...config, peer_ip: event.target.value })
              }
            />
            <span className="field-help">
              网段内可用主机（≠ 网关与 router_ip），分配给一次性验证对端
            </span>
          </div>

          <div className="field">
            <label htmlFor={`${idPrefix}-router-id`}>
              BIRD Router ID（router_id）
            </label>
            <input
              id={`${idPrefix}-router-id`}
              type="text"
              value={config.router_id}
              onChange={(event) =>
                onChange({ ...config, router_id: event.target.value })
              }
            />
            <span className="field-help">
              非零单播 IPv4 标识，写入 bird.conf 的 router id
            </span>
          </div>
        </div>
      </fieldset>

      <fieldset className="rip-fieldset" disabled={disabled}>
        <legend>RIP 定时器与静态通告前缀</legend>
        <div className="field-row">
          <div className="field">
            <label htmlFor={`${idPrefix}-update-time`}>
              更新周期（update_time，秒）
            </label>
            <input
              id={`${idPrefix}-update-time`}
              type="text"
              inputMode="numeric"
              value={numericValue("update_time")}
              onChange={(event) =>
                onNumericChange("update_time", event.target.value)
              }
              onBlur={() => onNumericBlur("update_time")}
            />
            <span className="field-help">整数范围 2～60 秒（默认 5 秒）</span>
          </div>

          <div className="field">
            <label htmlFor={`${idPrefix}-timeout-time`}>
              路由超时（timeout_time，秒）
            </label>
            <input
              id={`${idPrefix}-timeout-time`}
              type="text"
              inputMode="numeric"
              value={numericValue("timeout_time")}
              onChange={(event) =>
                onNumericChange("timeout_time", event.target.value)
              }
              onBlur={() => onNumericBlur("timeout_time")}
            />
            <span className="field-help">
              整数范围 10～300 秒，且不得小于 update_time 的 3 倍
            </span>
          </div>
        </div>

        <div className="field">
          <label htmlFor={`${idPrefix}-advertised-routes`}>
            静态通告路由（advertised_routes，每行一条 CIDR）
          </label>
          <textarea
            id={`${idPrefix}-advertised-routes`}
            className="rip-routes-textarea"
            value={routesText}
            onChange={(event) => onRoutesChange(event.target.value)}
            onBlur={onRoutesBlur}
          />
          <span className="field-help">
            {spec.ripVersion === 1
              ? "1～8 条不重复且不与隔离网段重叠的有类 IPv4 前缀（A 类 /8、B 类 /16、C 类 /24）。"
              : "1～8 条不重复且不与隔离网段重叠的 CIDR/VLSM IPv4 前缀（/8～/30）。"}
          </span>
        </div>
      </fieldset>

      {spec.supportsAuth && (
        <fieldset className="rip-fieldset" disabled={disabled}>
          <legend>RFC 2453 RIPv2 明文认证（可选）</legend>
          <div className="field-row">
            <div className="field">
              <label htmlFor={`${idPrefix}-auth-mode`}>
                认证模式（auth_mode）
              </label>
              <select
                id={`${idPrefix}-auth-mode`}
                value={config.auth_mode ?? "none"}
                onChange={(event) =>
                  onChange(
                    normalizeAuthModeChange(
                      config,
                      event.target.value as "none" | "plaintext",
                      savedAuthPassword,
                    ),
                  )
                }
              >
                <option value="none">关闭认证（none）</option>
                <option value="plaintext">
                  明文口令认证（plaintext · RFC 2453 Type 2）
                </option>
              </select>
              <span className="field-help">
                启用 plaintext 后，BIRD 仅接受携带匹配口令的 RIPv2 报文
              </span>
            </div>

            <div className="field">
              <label htmlFor={`${idPrefix}-auth-password`}>
                明文认证口令（auth_password）
              </label>
              <input
                id={`${idPrefix}-auth-password`}
                type="password"
                autoComplete="off"
                disabled={disabled || config.auth_mode !== "plaintext"}
                value={config.auth_password ?? ""}
                onChange={(event) =>
                  onChange({ ...config, auth_password: event.target.value })
                }
              />
              <span className="field-help">
                1～16 位可见 ASCII（不含空白、引号、反斜杠、分号）；日志、连接说明与报告均脱敏隐藏
              </span>
            </div>
          </div>
        </fieldset>
      )}
    </div>
  );
}
