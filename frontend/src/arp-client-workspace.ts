import {
  arpClientAllowedScenarios, arpClientDefaults, validArpClientPair,
  type ArpClientConfig, type ArpClientMode,
} from "./arp-client-config.ts";
import type { Receipt } from "./http-client.ts";
import { validIpv4 } from "./dns-config.ts";

export const arpEndpoint = "/api/clients/arp-client";

export type ArpRequestForm = Omit<ArpClientConfig, "wire_profile" | "retries" | "source_ip" | "assigned_ip" | "server_mac"> & {
  server_mac: string | null;
  source_ip: string | null;
  assigned_ip: string | null;
  count: number;
};

export type ArpInterface = {
  name: string;
  mac: string;
  ipv4: string[];
  up: boolean;
};

export function arpInterfaceSource(iface?: ArpInterface): Pick<ArpRequestForm, "source_mac" | "source_ip"> {
  return {
    source_mac: iface?.mac ?? "",
    source_ip: iface?.ipv4.length === 1 ? iface.ipv4[0] : null,
  };
}

export function isNormalWhois(form: ArpRequestForm) {
  return form.mode === "whois" && form.request_scenario.mode === "normal";
}

export function arpRequestPayload(form: ArpRequestForm): ArpRequestForm {
  if (isNormalWhois(form)) return { ...form, server_mac: null };
  // Host source IPv4 stays in the draft so it can be restored when leaving RARP.
  return form.mode === "rarp" && form.source_ip !== null ? { ...form, source_ip: null } : form;
}

export type ArpLimits = {
  min_timeout_ms: number;
  max_timeout_ms: number;
  max_count: number;
  max_interval_ms: number;
};

type Round = {
  round: number;
  status: "mapped" | "timeout" | "send_error";
  sent: boolean | null;
  elapsed_ms: number | null;
  mapping: { mapping_ip: string; mapping_mac: string } | null;
  negative_silent: boolean | null;
  unexpected_responses: number | null;
  error: string | null;
};

export type ArpRun = Receipt & {
  status: "running" | "stopping" | "completed" | "stopped" | "failed";
  count: number;
  started: number;
  sent: number;
  in_flight: boolean;
  attempts: Round[];
  error: string | null;
};

export type ArpWorkspace = {
  session_id: string;
  last_form: ArpRequestForm | null;
  limits: ArpLimits;
  current: ArpRun | null;
  busy: boolean;
  storage_error: boolean;
  environment_error: string | null;
  legacy: {
    id: string;
    enabled: boolean;
    status: string;
    container_id: string | null;
    operation: unknown;
    error: string | null;
    runtime_error: string | null;
  } | null;
};

export const arpRequestDefaults: ArpRequestForm = {
  link: arpClientDefaults.link,
  source_mac: arpClientDefaults.source_mac,
  source_ip: arpClientDefaults.source_ip,
  server_mac: null,
  server_ip: arpClientDefaults.server_ip,
  assigned_ip: null,
  mode: arpClientDefaults.mode,
  request_scenario: arpClientDefaults.request_scenario,
  interval_ms: arpClientDefaults.interval_ms,
  timeout_ms: arpClientDefaults.timeout_ms,
  count: 1,
};

export const isActiveArpRun = (run?: ArpRun | null) =>
  run?.status === "running" || run?.status === "stopping";

export const legacyArpPending = (legacy?: ArpWorkspace["legacy"]) =>
  Boolean(legacy && (legacy.enabled || legacy.operation || legacy.container_id || legacy.error));

type ModeFields = Pick<ArpRequestForm, "source_ip" | "server_mac" | "server_ip" | "assigned_ip" | "request_scenario">;
export type ModeDrafts = Partial<Record<ArpClientMode, ModeFields>>;

export function switchArpMode(form: ArpRequestForm, mode: ArpClientMode, drafts: ModeDrafts): ArpRequestForm {
  if (mode === form.mode) return form;
  const { source_ip, server_mac, server_ip, assigned_ip, request_scenario } = form;
  const host = form.link.mode === "host-interface";
  drafts[form.mode] = {
    source_ip: host ? drafts[form.mode]?.source_ip ?? null : source_ip,
    server_mac, server_ip, assigned_ip, request_scenario,
  };
  const saved = drafts[mode];
  return {
    ...form,
    source_ip: host ? source_ip : saved?.source_ip ?? (mode === "rarp" ? null : arpClientDefaults.source_ip),
    server_mac: saved ? saved.server_mac : mode === "whois" ? null : arpClientDefaults.server_mac,
    server_ip: saved?.server_ip ?? arpClientDefaults.server_ip,
    assigned_ip: mode === "rarp" ? saved?.assigned_ip ?? arpClientDefaults.assigned_ip : null,
    request_scenario: saved?.request_scenario ?? { mode: arpClientAllowedScenarios[mode][0] },
    mode,
  };
}

function isRoleIp(value: string | null) {
  if (value === null || !validIpv4(value)) return false;
  const first = Number(value.split(".")[0]);
  return first > 0 && !(first >= 224 && first <= 239) && value !== "255.255.255.255";
}

function isMac(value: string) {
  return /^(?:[0-9a-f]{2}:){5}[0-9a-f]{2}$/i.test(value)
    && value !== "00:00:00:00:00:00" && (parseInt(value.slice(0, 2), 16) & 1) === 0;
}

export function prepareArpSingle(form: ArpRequestForm, saved: ArpRequestForm, limits: ArpLimits): ArpRequestForm {
  return {
    ...form,
    count: Number.isInteger(form.count) && form.count >= 1 && form.count <= limits.max_count ? form.count : saved.count,
    interval_ms: Number.isInteger(form.interval_ms) && form.interval_ms >= 0
      && form.interval_ms <= limits.max_interval_ms ? form.interval_ms : saved.interval_ms,
  };
}

export function validateArpRequest(form: ArpRequestForm, limits: ArpLimits) {
  if (form.link.mode === "host-interface" && !/^[a-z0-9_][a-z0-9_.-]{0,14}$/i.test(form.link.interface))
    return { field: "interface", message: "请选择以太网接口。" };
  if (!isMac(form.source_mac)) return { field: "source_mac", message: "请输入有效的源 MAC。" };
  if (!isNormalWhois(form) &&
      (form.server_mac === null || !isMac(form.server_mac) || form.server_mac.toLowerCase() === form.source_mac.toLowerCase()))
    return { field: "server_mac", message: "请输入有效且不同于源 MAC 的对端 MAC。" };
  if (!isRoleIp(form.server_ip)) return { field: "server_ip", message: "请输入有效的对端 IPv4 地址。" };
  if (form.mode !== "rarp" && (!isRoleIp(form.source_ip) || form.source_ip === form.server_ip))
    return { field: "source_ip", message: "请输入有效且不同于对端 IP 的源 IPv4 地址。" };
  if (form.mode === "rarp" && !isRoleIp(form.assigned_ip))
    return { field: "assigned_ip", message: "请输入有效的预期分配 IP。" };
  if (!validArpClientPair(form.mode, form.request_scenario.mode))
    return { field: "scenario", message: "请选择当前操作支持的请求场景。" };
  for (const [field, min, max, label] of [
    ["timeout_ms", limits.min_timeout_ms, limits.max_timeout_ms, "应答超时"],
    ["count", 1, limits.max_count, "次数"],
    ["interval_ms", 0, limits.max_interval_ms, "发送间隔"],
  ] as const) {
    if (!Number.isInteger(form[field]) || form[field] < min || form[field] > max)
      return { field, message: `${label}范围为 ${min} 至 ${max}。` };
  }
  return null;
}
