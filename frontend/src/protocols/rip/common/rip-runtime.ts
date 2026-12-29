import type { RuntimeEnvelope } from "../../../shared/runtime-status.ts";

export type RipInterface = {
  name: string;
  ifindex: number;
  iflink: number;
  mac: string;
  mtu: number;
  ipv4?: string;
};

export type RipRouteEntry = {
  prefix: string;
  source: string;
  protocol: string;
  route_type: string;
  preference: number;
  metric: number;
  next_hop: string | null;
  interface: string | null;
  since: string;
};

export type RipNeighborEntry = {
  ip: string;
  interface: string;
  metric: number;
  routes: number;
  seen: string;
};

export type RipCounters = {
  tx_request: number;
  tx_response: number;
  rx_request: number;
  rx_response: number;
  malformed: number;
};

export type RipRuntime = {
  schema_version: number;
  protocol: "rip";
  rip_version: 1 | 2;
  boot_id: string;
  runtime_id: string;
  config_sha256: string;
  worker_ready_after_bind: boolean;
  event_loop_age_ms: number;
  bird: {
    ready: boolean;
    running: boolean;
    pid: number | null;
    version: string;
    rip_version: 1 | 2;
    router_id: string;
    subnet_cidr: string;
    router_ip: string;
    peer_ip: string;
    gateway_ip: string;
    update_time: number;
    timeout_time: number;
    advertised_routes: string[];
    auth_mode?: string;
    routes: RipRouteEntry[];
    routes_truncated?: boolean;
    neighbors: RipNeighborEntry[];
  };
  interfaces: {
    management: RipInterface | null;
    data: RipInterface | null;
  };
  counters: RipCounters;
  last_packet: Record<string, unknown> | null;
  recent_events: Array<Record<string, unknown>>;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function asInterface(value: unknown): RipInterface | null {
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

function asRoute(value: unknown): RipRouteEntry | null {
  if (!isRecord(value)) return null;
  if (
    typeof value.prefix !== "string" ||
    typeof value.source !== "string" ||
    typeof value.protocol !== "string" ||
    typeof value.metric !== "number"
  ) {
    return null;
  }
  return {
    prefix: value.prefix,
    source: value.source,
    protocol: value.protocol,
    route_type: typeof value.route_type === "string" ? value.route_type : "",
    preference: typeof value.preference === "number" ? value.preference : 0,
    metric: value.metric,
    next_hop: typeof value.next_hop === "string" ? value.next_hop : null,
    interface: typeof value.interface === "string" ? value.interface : null,
    since: typeof value.since === "string" ? value.since : "",
  };
}

function asNeighbor(value: unknown): RipNeighborEntry | null {
  if (!isRecord(value)) return null;
  if (
    typeof value.ip !== "string" ||
    typeof value.interface !== "string" ||
    typeof value.metric !== "number" ||
    typeof value.routes !== "number"
  ) {
    return null;
  }
  return {
    ip: value.ip,
    interface: value.interface,
    metric: value.metric,
    routes: value.routes,
    seen: typeof value.seen === "string" ? value.seen : "",
  };
}

function num(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? value : 0;
}

export function currentRipRuntime(
  expectedVersion: 1 | 2,
  envelope: RuntimeEnvelope<RipRuntime> | null,
  containerId: string | null,
): RipRuntime | null {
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
  if (
    value.protocol !== "rip" ||
    value.schema_version !== 1 ||
    value.rip_version !== expectedVersion
  ) {
    return null;
  }
  if (
    typeof value.boot_id !== "string" ||
    typeof value.runtime_id !== "string" ||
    typeof value.config_sha256 !== "string" ||
    typeof value.worker_ready_after_bind !== "boolean" ||
    typeof value.event_loop_age_ms !== "number"
  ) {
    return null;
  }
  const bird = value.bird;
  const interfaces = value.interfaces;
  const counters = value.counters;
  if (!isRecord(bird) || !isRecord(interfaces) || !isRecord(counters)) {
    return null;
  }
  if (
    typeof bird.ready !== "boolean" ||
    typeof bird.running !== "boolean" ||
    typeof bird.version !== "string" ||
    bird.rip_version !== expectedVersion ||
    typeof bird.router_id !== "string" ||
    typeof bird.subnet_cidr !== "string" ||
    typeof bird.router_ip !== "string" ||
    typeof bird.peer_ip !== "string" ||
    typeof bird.gateway_ip !== "string" ||
    typeof bird.update_time !== "number" ||
    typeof bird.timeout_time !== "number"
  ) {
    return null;
  }
  const routes = Array.isArray(bird.routes)
    ? bird.routes.map(asRoute).filter((item): item is RipRouteEntry => item !== null)
    : [];
  const neighbors = Array.isArray(bird.neighbors)
    ? bird.neighbors
        .map(asNeighbor)
        .filter((item): item is RipNeighborEntry => item !== null)
    : [];
  const advertised = Array.isArray(bird.advertised_routes)
    ? bird.advertised_routes.filter((x): x is string => typeof x === "string")
    : [];

  return {
    schema_version: value.schema_version,
    protocol: "rip",
    rip_version: expectedVersion,
    boot_id: value.boot_id,
    runtime_id: value.runtime_id,
    config_sha256: value.config_sha256,
    worker_ready_after_bind: value.worker_ready_after_bind,
    event_loop_age_ms: value.event_loop_age_ms,
    bird: {
      ready: bird.ready,
      running: bird.running,
      pid: typeof bird.pid === "number" ? bird.pid : null,
      version: bird.version,
      rip_version: expectedVersion,
      router_id: bird.router_id,
      subnet_cidr: bird.subnet_cidr,
      router_ip: bird.router_ip,
      peer_ip: bird.peer_ip,
      gateway_ip: bird.gateway_ip,
      update_time: bird.update_time,
      timeout_time: bird.timeout_time,
      advertised_routes: advertised,
      auth_mode: typeof bird.auth_mode === "string" ? bird.auth_mode : undefined,
      routes,
      routes_truncated: bird.routes_truncated === true,
      neighbors,
    },
    interfaces: {
      management: asInterface(interfaces.management),
      data: asInterface(interfaces.data),
    },
    counters: {
      tx_request: num(counters.tx_request),
      tx_response: num(counters.tx_response),
      rx_request: num(counters.rx_request),
      rx_response: num(counters.rx_response),
      malformed: num(counters.malformed),
    },
    last_packet: isRecord(value.last_packet) ? value.last_packet : null,
    recent_events: Array.isArray(value.recent_events)
      ? value.recent_events.filter(isRecord)
      : [],
  };
}

export function ripLocalReady(
  runtime: RipRuntime | null,
  workerAgeMs: number,
): boolean {
  return Boolean(
    runtime &&
      runtime.worker_ready_after_bind &&
      runtime.bird.ready &&
      runtime.bird.running &&
      Number.isFinite(workerAgeMs) &&
      workerAgeMs <= 2000,
  );
}
