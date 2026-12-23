import { guideText, lazyGuidanceLabels } from "../../../framework/protocol-description.ts";
export type BfdRuntime = {
  schema_version: 1;
  protocol: "bfd";
  boot_id: string;
  runtime_id: string;
  worker_ready_after_bind: boolean;
  event_loop_age_ms: number;
  local_state: string;
  diagnostic: number;
  remote_state: string;
  remote_discriminator: number;
  last_valid_age_ms: number | null;
  negotiated_tx_us: number | null;
  receive_detection_us: number;
  epoch_id: number;
  epoch_peer_discriminator: number;
  scenario: {
    mode: string;
    phase: string;
    poll_started: boolean;
    poll_completed: boolean;
    windows_started: number;
  };
  counters: Record<string, number>;
};
export type BfdRuntimeEnvelope = {
  available: boolean;
  reason?: string;
  source_container_id?: string;
  sample_age_ms?: number;
  runtime?: BfdRuntime;
};
export const bfdStateLabels: Record<string, string> = lazyGuidanceLabels(() => ({
  Up: guideText("bfd.overview.bfd-runtime.001"),
  Down: guideText("bfd.overview.bfd-runtime.002"),
  Init: guideText("bfd.overview.bfd-runtime.003"),
  AdminDown: guideText("bfd.overview.bfd-runtime.004"),
}));
export const bfdDiagnosticLabels: Record<number, string> = lazyGuidanceLabels(() => ({
  0: guideText("bfd.overview.bfd-runtime.005"),
  1: guideText("bfd.overview.bfd-runtime.006"),
  2: guideText("bfd.overview.bfd-runtime.007"),
  3: guideText("bfd.overview.bfd-runtime.008"),
  4: guideText("bfd.overview.bfd-runtime.009"),
  5: guideText("bfd.overview.bfd-runtime.010"),
  6: guideText("bfd.overview.bfd-runtime.011"),
  7: guideText("bfd.overview.bfd-runtime.012"),
  8: guideText("bfd.overview.bfd-runtime.013"),
}));
/** Never render an Up from a previous selected source container or unsupported status schema. */
export function currentBfdRuntime(
  value: BfdRuntimeEnvelope | null,
  containerId: string | null,
): BfdRuntime | null {
  const r = value?.runtime;
  const numeric = (v: unknown) =>
    typeof v === "number" && Number.isFinite(v) && v >= 0;
  return value?.available === true &&
    containerId !== null &&
    value.source_container_id === containerId &&
    r?.schema_version === 1 &&
    r.protocol === "bfd" &&
    typeof r.worker_ready_after_bind === "boolean" &&
    numeric(r.event_loop_age_ms) &&
    Object.hasOwn(bfdStateLabels, r.local_state) &&
    Object.hasOwn(bfdStateLabels, r.remote_state) &&
    [
      r.diagnostic,
      r.remote_discriminator,
      r.receive_detection_us,
      r.epoch_id,
      r.epoch_peer_discriminator,
    ].every(numeric) &&
    (r.negotiated_tx_us === null || numeric(r.negotiated_tx_us)) &&
    (r.last_valid_age_ms === null || numeric(r.last_valid_age_ms)) &&
    r.scenario &&
    typeof r.scenario.mode === "string" &&
    typeof r.scenario.phase === "string" &&
    typeof r.scenario.poll_started === "boolean" &&
    typeof r.scenario.poll_completed === "boolean" &&
    numeric(r.scenario.windows_started) &&
    r.counters &&
    [
      "rx_total",
      "accepted",
      "rejected",
      "tx_periodic",
      "tx_final",
      "suppressed",
    ].every((k) => numeric(r.counters[k]))
    ? r
    : null;
}

export { runtimeHeartbeatAge as bfdHeartbeatAge } from "../../../shared/runtime-status.ts";

export function bfdRuntimeIsReady(runtime: BfdRuntime | null, heartbeatAgeMs: number): runtime is BfdRuntime {
  return Boolean(runtime?.worker_ready_after_bind && heartbeatAgeMs <= 2000);
}

export function bfdPeerObservation(runtime: BfdRuntime) {
  if (runtime.last_valid_age_ms === null) return null;
  return {
    state: runtime.remote_state,
    ageMs: runtime.last_valid_age_ms,
    timedOut: runtime.local_state === "Down" && runtime.diagnostic === 1 && runtime.remote_discriminator === 0,
    discriminator: runtime.remote_discriminator || null,
  };
}
