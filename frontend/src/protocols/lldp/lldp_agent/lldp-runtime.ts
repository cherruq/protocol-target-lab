import type { RuntimeEnvelope } from "../../../shared/runtime-status.ts";

export type LldpInterface = {
  name: string;
  ifindex: number;
  iflink: number;
  mac: string;
  mtu: number;
  ipv4?: string;
};

export type LldpChassis = {
  system_name?: string;
  chassis_id_type?: string | null;
  chassis_id?: string | null;
  system_description?: string | null;
};

export type LldpNeighbor = {
  interface: string;
  via: string | null;
  age: string | null;
  system_name: string | null;
  chassis_id_type: string | null;
  chassis_id: string | null;
  system_description: string | null;
  port_id_type: string | null;
  port_id: string | null;
  port_description: string | null;
  ttl: number | null;
};

export type LldpCounters = {
  tx_frames: number;
  rx_frames: number;
  malformed_rx_frames: number;
  shutdown_rx_frames: number;
};

export type LldpRuntime = {
  schema_version: number;
  protocol: "lldp";
  boot_id: string;
  runtime_id: string;
  config_sha256: string;
  worker_ready_after_bind: boolean;
  event_loop_age_ms: number;
  lldpd: {
    ready: boolean;
    running: boolean;
    pid: number | null;
    version: string;
    receive_only: boolean;
    expected_ttl: number;
    chassis: LldpChassis;
    neighbors: LldpNeighbor[];
  };
  interfaces: {
    management: LldpInterface | null;
    data: LldpInterface | null;
  };
  counters: LldpCounters;
  last_tx: Record<string, unknown> | null;
  last_rx: Record<string, unknown> | null;
  recent_events: Array<Record<string, unknown>>;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function asInterface(value: unknown): LldpInterface | null {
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

export function currentLldpRuntime(
  envelope: RuntimeEnvelope<LldpRuntime> | null,
  containerId: string | null,
): LldpRuntime | null {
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
  if (value.protocol !== "lldp" || value.schema_version !== 1) return null;
  if (
    typeof value.boot_id !== "string" ||
    typeof value.runtime_id !== "string" ||
    typeof value.config_sha256 !== "string" ||
    typeof value.worker_ready_after_bind !== "boolean" ||
    typeof value.event_loop_age_ms !== "number"
  ) {
    return null;
  }
  const lldpd = value.lldpd;
  const interfaces = value.interfaces;
  const counters = value.counters;
  if (!isRecord(lldpd) || !isRecord(interfaces) || !isRecord(counters)) {
    return null;
  }
  if (
    typeof lldpd.ready !== "boolean" ||
    typeof lldpd.running !== "boolean" ||
    typeof lldpd.version !== "string" ||
    typeof lldpd.receive_only !== "boolean" ||
    typeof lldpd.expected_ttl !== "number"
  ) {
    return null;
  }
  const neighbors = Array.isArray(lldpd.neighbors)
    ? (lldpd.neighbors.filter(isRecord) as LldpNeighbor[])
    : [];
  return {
    schema_version: value.schema_version,
    protocol: "lldp",
    boot_id: value.boot_id,
    runtime_id: value.runtime_id,
    config_sha256: value.config_sha256,
    worker_ready_after_bind: value.worker_ready_after_bind,
    event_loop_age_ms: value.event_loop_age_ms,
    lldpd: {
      ready: lldpd.ready,
      running: lldpd.running,
      pid: typeof lldpd.pid === "number" ? lldpd.pid : null,
      version: lldpd.version,
      receive_only: lldpd.receive_only,
      expected_ttl: lldpd.expected_ttl,
      chassis: isRecord(lldpd.chassis) ? (lldpd.chassis as LldpChassis) : {},
      neighbors,
    },
    interfaces: {
      management: asInterface(interfaces.management),
      data: asInterface(interfaces.data),
    },
    counters: {
      tx_frames: typeof counters.tx_frames === "number" ? counters.tx_frames : 0,
      rx_frames: typeof counters.rx_frames === "number" ? counters.rx_frames : 0,
      malformed_rx_frames:
        typeof counters.malformed_rx_frames === "number"
          ? counters.malformed_rx_frames
          : 0,
      shutdown_rx_frames:
        typeof counters.shutdown_rx_frames === "number"
          ? counters.shutdown_rx_frames
          : 0,
    },
    last_tx: isRecord(value.last_tx) ? value.last_tx : null,
    last_rx: isRecord(value.last_rx) ? value.last_rx : null,
    recent_events: Array.isArray(value.recent_events)
      ? value.recent_events.filter(isRecord)
      : [],
  };
}

export function lldpLocalReady(
  runtime: LldpRuntime | null,
  workerAgeMs: number,
): boolean {
  return Boolean(
    runtime &&
      runtime.worker_ready_after_bind &&
      runtime.lldpd.ready &&
      runtime.lldpd.running &&
      Number.isFinite(workerAgeMs) &&
      workerAgeMs <= 2000,
  );
}
