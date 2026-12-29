import type { RuntimeEnvelope } from "../../../shared/runtime-status.ts";

export type DhcpInterface = {
  name: string;
  ifindex: number;
  iflink: number;
  mac: string;
  mtu: number;
  ipv4?: string;
};

export type DhcpLease = {
  expiry: number;
  expires_in_seconds: number;
  mac: string;
  ip: string;
  hostname: string | null;
  client_id: string | null;
};

export type DhcpCounters = {
  discover: number;
  offer: number;
  request: number;
  ack: number;
  nak: number;
  release: number;
  decline: number;
  inform: number;
  malformed: number;
};

export type DhcpRuntime = {
  schema_version: number;
  protocol: "dhcp";
  boot_id: string;
  runtime_id: string;
  config_sha256: string;
  worker_ready_after_bind: boolean;
  event_loop_age_ms: number;
  dnsmasq: {
    ready: boolean;
    running: boolean;
    pid: number | null;
    version: string;
    authoritative: boolean;
    subnet_cidr: string;
    server_ip: string;
    gateway_ip: string;
    pool_start: string;
    pool_end: string;
    lease_seconds: number;
    leases: DhcpLease[];
    leases_truncated?: boolean;
  };
  interfaces: {
    management: DhcpInterface | null;
    data: DhcpInterface | null;
  };
  counters: DhcpCounters;
  last_packet: Record<string, unknown> | null;
  recent_events: Array<Record<string, unknown>>;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function asInterface(value: unknown): DhcpInterface | null {
  if (!isRecord(value)) return null;
  if (
    typeof value.name !== "string" ||
    typeof value.ifindex !== "number" ||
    typeof value.iflink !== "number" ||
    typeof value.mac !== "string" ||
    typeof value.mtu !== "number"
  ) {
    return null;
  }
  return {
    name: value.name,
    ifindex: value.ifindex,
    iflink: value.iflink,
    mac: value.mac,
    mtu: value.mtu,
    ipv4: typeof value.ipv4 === "string" ? value.ipv4 : undefined,
  };
}

function asLease(value: unknown): DhcpLease | null {
  if (!isRecord(value)) return null;
  if (
    typeof value.expiry !== "number" ||
    typeof value.expires_in_seconds !== "number" ||
    typeof value.mac !== "string" ||
    typeof value.ip !== "string"
  ) {
    return null;
  }
  return {
    expiry: value.expiry,
    expires_in_seconds: value.expires_in_seconds,
    mac: value.mac,
    ip: value.ip,
    hostname: typeof value.hostname === "string" ? value.hostname : null,
    client_id: typeof value.client_id === "string" ? value.client_id : null,
  };
}

function num(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? value : 0;
}

export function currentDhcpRuntime(
  envelope: RuntimeEnvelope<DhcpRuntime> | null,
  containerId: string | null,
): DhcpRuntime | null {
  if (
    !(
      envelope?.available === true &&
      containerId !== null &&
      envelope.source_container_id === containerId
    )
  ) {
    return null;
  }
  const value = envelope.runtime;
  if (!isRecord(value)) return null;
  if (value.protocol !== "dhcp" || value.schema_version !== 1) return null;
  if (
    typeof value.boot_id !== "string" ||
    typeof value.runtime_id !== "string" ||
    typeof value.config_sha256 !== "string" ||
    typeof value.worker_ready_after_bind !== "boolean" ||
    typeof value.event_loop_age_ms !== "number"
  ) {
    return null;
  }
  const dm = value.dnsmasq;
  const interfaces = value.interfaces;
  const counters = value.counters;
  if (!isRecord(dm) || !isRecord(interfaces) || !isRecord(counters)) {
    return null;
  }
  if (
    typeof dm.ready !== "boolean" ||
    typeof dm.running !== "boolean" ||
    typeof dm.version !== "string" ||
    typeof dm.authoritative !== "boolean" ||
    typeof dm.subnet_cidr !== "string" ||
    typeof dm.server_ip !== "string" ||
    typeof dm.gateway_ip !== "string" ||
    typeof dm.pool_start !== "string" ||
    typeof dm.pool_end !== "string" ||
    typeof dm.lease_seconds !== "number"
  ) {
    return null;
  }
  const leases = Array.isArray(dm.leases)
    ? dm.leases.map(asLease).filter((item): item is DhcpLease => item !== null)
    : [];
  return {
    schema_version: value.schema_version,
    protocol: "dhcp",
    boot_id: value.boot_id,
    runtime_id: value.runtime_id,
    config_sha256: value.config_sha256,
    worker_ready_after_bind: value.worker_ready_after_bind,
    event_loop_age_ms: value.event_loop_age_ms,
    dnsmasq: {
      ready: dm.ready,
      running: dm.running,
      pid: typeof dm.pid === "number" ? dm.pid : null,
      version: dm.version,
      authoritative: dm.authoritative,
      subnet_cidr: dm.subnet_cidr,
      server_ip: dm.server_ip,
      gateway_ip: dm.gateway_ip,
      pool_start: dm.pool_start,
      pool_end: dm.pool_end,
      lease_seconds: dm.lease_seconds,
      leases,
      leases_truncated: dm.leases_truncated === true,
    },
    interfaces: {
      management: asInterface(interfaces.management),
      data: asInterface(interfaces.data),
    },
    counters: {
      discover: num(counters.discover),
      offer: num(counters.offer),
      request: num(counters.request),
      ack: num(counters.ack),
      nak: num(counters.nak),
      release: num(counters.release),
      decline: num(counters.decline),
      inform: num(counters.inform),
      malformed: num(counters.malformed),
    },
    last_packet: isRecord(value.last_packet) ? value.last_packet : null,
    recent_events: Array.isArray(value.recent_events)
      ? value.recent_events.filter(isRecord)
      : [],
  };
}

export function dhcpLocalReady(
  runtime: DhcpRuntime | null,
  workerAgeMs: number,
): boolean {
  return Boolean(
    runtime &&
      runtime.worker_ready_after_bind &&
      runtime.dnsmasq.ready &&
      runtime.dnsmasq.running &&
      Number.isFinite(workerAgeMs) &&
      workerAgeMs <= 2000,
  );
}
