import { useEffect, useRef, useState } from "react";
import { invokeRole, submitRole } from "../framework/role-api";

type VerificationSnapshot = {
  session_id: string;
  cases: string[];
  paths: string[];
  current: { instance_id: string; status: string } | null;
};

export default function useProtocolTests<S extends VerificationSnapshot>(
  instanceId: string,
  role: string,
) {
  const [snapshot, setSnapshot] = useState<S | null>(null);
  const [fetchError, setFetchError] = useState("");
  const [startError, setStartError] = useState("");
  const [notice, setNotice] = useState("");
  const starting = useRef(false);
  const [submitting, setSubmitting] = useState(false);
  const mounted = useRef(false);
  const sequence = useRef(0);
  const inFlight = useRef<Promise<void> | null>(null);
  const session = useRef<string | null>(null);
  const active = useRef(false);
  active.current = submitting || snapshot?.current?.status === "running";

  async function refresh(force = false): Promise<void> {
    if (inFlight.current && !force) return inFlight.current;
    const generation = ++sequence.current;
    const task = (async () => {
      try {
        const next = await invokeRole<S>(
          role,
          "verification.status",
        );
        if (!mounted.current || generation !== sequence.current) return;
        if (
          !Array.isArray(next.cases) ||
          !Array.isArray(next.paths) ||
          typeof next.session_id !== "string"
        )
          throw new Error("测试接口缺少用例、参数或管理服务会话信息。");
        const restarted = Boolean(
          session.current && session.current !== next.session_id,
        );
        if (restarted) {
          if (active.current)
            setNotice(
              "管理服务已重启，原测试结果未保留，请重新执行；中断的临时容器会清理。",
            );
          setSubmitting(false);
          setStartError("");
        }
        session.current = next.session_id;
        if (next.current && next.current.instance_id !== instanceId) {
          setSnapshot({ ...next, current: null });
          setFetchError("测试结果与当前协议服务不一致，已隐藏该结果。");
          return;
        }
        setSnapshot(next);
        setFetchError("");
      } catch (error) {
        if (mounted.current && generation === sequence.current)
          setFetchError((error as Error).message);
      } finally {
        if (generation === sequence.current) inFlight.current = null;
      }
    })();
    inFlight.current = task;
    return task;
  }

  useEffect(() => {
    mounted.current = true;
    void refresh();
    const timer = window.setInterval(() => void refresh(), 2000);
    return () => {
      mounted.current = false;
      ++sequence.current;
      inFlight.current = null;
      window.clearInterval(timer);
    };
  }, [instanceId, role]);

  async function start(input: unknown) {
    if (starting.current) return;
    starting.current = true;
    setSubmitting(true);
    setStartError("");
    setNotice("");
    try {
      await submitRole(role, "verification.start", input);
      if (!mounted.current) return;
      setSnapshot((current) => current && { ...current, current: null });
      await refresh(true);
    } catch (error) {
      if (mounted.current) setStartError((error as Error).message);
    } finally {
      starting.current = false;
      setSubmitting(false);
    }
  }

  return {
    snapshot,
    fetchError,
    startError,
    notice,
    submitting,
    start,
  };
}
