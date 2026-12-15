import { invokeRole } from "../framework/role-api";
import { useEffect, useState } from "react";

type LogFrame = { lines: string[]; source: string };

export default function RoleLogs({
  role,
  active,
}: {
  role: string;
  active: boolean;
}) {
  const [lines, setLines] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [connected, setConnected] = useState(false);

  useEffect(() => {
    setError("");
    setConnected(false);
    let disposed = false;
    let live = false;
    void invokeRole<LogFrame>(role, "logs")
      .then((frame) => {
        if (!disposed && !live && Array.isArray(frame.lines))
          setLines(frame.lines.slice(-200));
      })
      .catch((cause) => {
        if (!disposed && !live) setError((cause as Error).message);
      });
    if (!active)
      return () => {
        disposed = true;
      };
    const source = new EventSource(
      `/api/roles/${encodeURIComponent(role)}/logs`,
    );
    const onLogs = (event: MessageEvent<string>) => {
      try {
        const frame = JSON.parse(event.data) as LogFrame;
        if (!Array.isArray(frame.lines)) throw new Error("日志格式无效");
        live = true;
        setLines(frame.lines.slice(-200));
        setError("");
        setConnected(true);
      } catch {
        setConnected(false);
        setError("日志帧格式无效，当前日志待确认。");
      }
    };
    source.addEventListener("logs", onLogs as EventListener);
    source.onerror = () => {
      setConnected(false);
      setError("日志连接中断；服务与任务不受影响。");
    };
    return () => {
      disposed = true;
      source.removeEventListener("logs", onLogs as EventListener);
      source.close();
    };
  }, [role, active]);

  return (
    <section className="panel log-panel" aria-labelledby={`${role}-logs`}>
      <div className="panel-heading">
        <h2 id={`${role}-logs`}>日志</h2>
        <span className={`stream-status ${connected ? "connected" : ""}`}>
          {active ? (connected ? "实时" : "连接中") : "未运行"}
        </span>
      </div>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      <pre className="log-content">
        {lines.length ? lines.join("\n") : "暂无日志"}
      </pre>
      <p className="log-footer">关闭或断开日志不会停止服务或任务。</p>
    </section>
  );
}
