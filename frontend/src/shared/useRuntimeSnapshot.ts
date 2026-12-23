import { RoleApiError, invokeRole } from "../framework/role-api";
import { useEffect, useState } from "react";
import type { RuntimeEnvelope, RuntimeTarget } from "./runtime-status.ts";

/** Read-only current-source polling. No probe, peer generation or protocol-specific state mutation. */
export default function useRuntimeSnapshot<R>(
  { id, containerId, status, disconnected }: RuntimeTarget,
  selectRuntime: (
    snapshot: RuntimeEnvelope<R> | null,
    containerId: string | null,
  ) => R | null,
  refreshIntervalMs: number,
  role: string,
) {
  const [snapshot, setSnapshot] = useState<RuntimeEnvelope<R> | null>(null);
  const [error, setError] = useState("");
  const [receivedAt, setReceivedAt] = useState(0);
  const [now, setNow] = useState(performance.now());
  useEffect(() => {
    let disposed = false,
      inFlight = false;
    setSnapshot(null);
    setError("");
    if (disconnected || status !== "running" || !containerId) return;
    async function refresh() {
      if (inFlight || disposed) return;
      inFlight = true;
      try {
        const data = await invokeRole<RuntimeEnvelope<R>>(role, "runtime");
        if (disposed) return;
        if (data.available && !selectRuntime(data, containerId))
          throw new Error("运行态来源或格式不匹配，待重新核对。");
        setSnapshot(data);
        setReceivedAt(performance.now());
        setNow(performance.now());
        setError("");
      } catch (cause) {
        if (!disposed) {
          setSnapshot(null);
          setError(
            cause instanceof RoleApiError && cause.code === "timeout"
              ? "运行态读取超时，当前会话待确认。"
              : (cause as Error).message,
          );
        }
      } finally {
        inFlight = false;
      }
    }
    void refresh();
    const interval = window.setInterval(
      () => void refresh(),
      refreshIntervalMs,
    );
    const clock = window.setInterval(() => setNow(performance.now()), 1000);
    return () => {
      disposed = true;
      window.clearInterval(interval);
      window.clearInterval(clock);
    };
  }, [
    id,
    containerId,
    status,
    disconnected,
    selectRuntime,
    refreshIntervalMs,
    role,
  ]);
  const snapshotExpired = now - receivedAt > 5000 || now < receivedAt;
  const runtime =
    !disconnected && status === "running" && !snapshotExpired
      ? selectRuntime(snapshot, containerId)
      : null;
  return { runtime, snapshot, snapshotExpired, receivedAt, now, error };
}
