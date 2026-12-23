import { guideText, lazyGuidanceLabels } from "../../../framework/protocol-description.ts";

export function validIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) return false;
  return parts.every(
    (part) => /^(?:0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255,
  );
}

export const arpClientModes = [
  "whois",
  "response-fuzz",
  "rarp",
  "inarp",
] as const;
export type ArpClientMode = (typeof arpClientModes)[number];

export const arpClientScenarios = [
  "normal",
  "wrong-target-ip",
  "wrong-target-mac",
  "unknown-tha",
  "short-arp",
  "nonzero-rarp-proto",
  "nonzero-whois-tha",
] as const;
export type ArpClientScenario = (typeof arpClientScenarios)[number];

export type ArpClientLink =
  | { mode: "docker-bridge" }
  | { mode: "host-interface"; interface: string };

export type ArpClientConfig = {
  wire_profile: "ethernet-ipv4-active-arp";
  link: ArpClientLink;
  source_mac: string;
  source_ip: string;
  server_mac: string;
  server_ip: string;
  assigned_ip: string;
  mode: ArpClientMode;
  request_scenario: { mode: ArpClientScenario };
  interval_ms: number;
  timeout_ms: number;
  retries: number;
};

export const arpClientDefaults: ArpClientConfig = {
  wire_profile: "ethernet-ipv4-active-arp",
  link: { mode: "docker-bridge" },
  source_mac: "02:00:00:00:01:10",
  source_ip: "198.18.1.10",
  server_mac: "02:00:00:00:01:20",
  server_ip: "198.18.1.20",
  assigned_ip: "198.18.1.10",
  mode: "whois",
  request_scenario: { mode: "normal" },
  interval_ms: 500,
  timeout_ms: 1000,
  retries: 0,
};

export const arpClientModeLabels: Record<ArpClientMode, string> = lazyGuidanceLabels(() => ({
  whois: guideText("arp_client.configuration.mode.whois"),
  "response-fuzz": guideText("arp_client.configuration.mode.response_fuzz"),
  rarp: guideText("arp_client.configuration.mode.rarp"),
  inarp: guideText("arp_client.configuration.mode.inarp"),
}));

export const arpClientScenarioLabels: Record<ArpClientScenario, string> = lazyGuidanceLabels(() => ({
  normal: guideText("arp_client.configuration.scenario.normal"),
  "wrong-target-ip": guideText("arp_client.configuration.scenario.wrong_target_ip"),
  "wrong-target-mac": guideText("arp_client.configuration.scenario.wrong_target_mac"),
  "unknown-tha": guideText("arp_client.configuration.scenario.unknown_tha"),
  "short-arp": guideText("arp_client.configuration.scenario.short_arp"),
  "nonzero-rarp-proto": guideText("arp_client.configuration.scenario.nonzero_rarp_proto"),
  "nonzero-whois-tha": guideText("arp_client.configuration.scenario.nonzero_whois_tha"),
}));

export const arpClientAllowedScenarios: Record<
  ArpClientMode,
  readonly ArpClientScenario[]
> = {
  whois: ["normal", "wrong-target-ip", "short-arp", "nonzero-whois-tha"],
  "response-fuzz": [
    "normal",
    "wrong-target-ip",
    "short-arp",
    "nonzero-whois-tha",
  ],
  rarp: ["normal", "unknown-tha", "short-arp", "nonzero-rarp-proto"],
  inarp: ["normal", "wrong-target-mac", "short-arp"],
};

export const arpClientCases = [
  "OBSERVE_REQUEST",
  "MAPPING",
  "REJECT_REPLY",
  "TIMEOUT",
  "ALL",
] as const;
export type ArpClientCase = (typeof arpClientCases)[number];

export const arpClientCaseLabels: Record<string, string> = lazyGuidanceLabels(() => ({
  OBSERVE_REQUEST: guideText("arp_client.verification.case.observe_request"),
  MAPPING: guideText("arp_client.verification.case.mapping"),
  REJECT_REPLY: guideText("arp_client.verification.case.reject_reply"),
  TIMEOUT: guideText("arp_client.verification.case.timeout"),
  ALL: guideText("arp_client.verification.case.all"),
}));

export function validArpClientPair(
  mode: ArpClientMode,
  scenario: ArpClientScenario,
): boolean {
  return arpClientAllowedScenarios[mode].includes(scenario);
}

export function positiveArpClientScenario(
  c: Pick<ArpClientConfig, "mode" | "request_scenario">,
): boolean {
  return (
    validArpClientPair(c.mode, c.request_scenario.mode) &&
    ["normal", "nonzero-rarp-proto", "nonzero-whois-tha"].includes(
      c.request_scenario.mode,
    )
  );
}

export type ArpClientBudget = {
  testable: boolean;
  total_ms: number;
  max_phase_ms: number;
  positive: boolean;
  reason: string | null;
};

export function arpClientBudget(
  c: Pick<ArpClientConfig, "mode" | "request_scenario" | "interval_ms" | "timeout_ms">,
  method: ArpClientCase = "ALL",
): ArpClientBudget {
  if (!arpClientCases.includes(method)) {
    throw new Error("不支持的 ARP Client 测试案例。");
  }
  const I = c.interval_ms;
  const T = c.timeout_ms;
  const W = I + T;
  const positive = positiveArpClientScenario(c);
  const phases = {
    OBSERVE_REQUEST: W + 1000,
    MAPPING: W + (positive ? 0 : T) + 1000,
    REJECT_REPLY: W + (positive ? 100 : T) + 1000,
    TIMEOUT: W + T + 1000,
  };
  const selected = method === "ALL" ? Object.values(phases) : [phases[method]];
  const total_ms = 2 * selected.reduce((a, b) => a + b, 0) + 4000;
  const max_phase_ms = Math.max(...selected);
  const reason =
    T < 250
      ? "响应期限小于 250 ms，缺少有界反向应答与取证窗口。"
      : max_phase_ms > 4000
        ? "所选案例的阶段预算超过 4 秒。"
        : total_ms > 30000
          ? "所选测试总预算超过 30 秒。"
          : null;
  return {
    testable: reason === null,
    total_ms,
    max_phase_ms,
    positive,
    reason,
  };
}
