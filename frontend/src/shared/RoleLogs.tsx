import { invokeRole } from "../framework/role-api";
import { useEffect, useMemo, useState } from "react";
import {
  LOG_ROTATION_SUMMARY,
  MAX_LOG_LINES,
  visibleLinesAfterClear,
} from "./log-stream";
import { useAutoScroll } from "./useAutoScroll";

type LogFrame = { lines: string[]; source: string };

export default function RoleLogs({
  role,
  active,
}: {
  role: string;
  active: boolean;
}) {
  const [lines, setLines] = useState<string[]>([]);
  const [clearedAnchor, setClearedAnchor] = useState<string[] | null>(null);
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
          setLines(frame.lines.slice(-MAX_LOG_LINES));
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
        setLines(frame.lines.slice(-MAX_LOG_LINES));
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

  const visibleLines = useMemo(
    () => visibleLinesAfterClear(lines, clearedAnchor),
    [lines, clearedAnchor],
  );
  const visibleText = visibleLines.join("\n");
  const { containerRef, following, hasNew, onScroll, followBottom } =
    useAutoScroll<HTMLPreElement>(visibleText);

  function clearView() {
    setClearedAnchor(lines.slice());
    followBottom();
  }

  function restoreView() {
    setClearedAnchor(null);
    followBottom();
  }

  const limitText =
    clearedAnchor !== null
      ? `已清屏 · 新产生 ${visibleLines.length} 行（窗口缓存 ${lines.length} / ${MAX_LOG_LINES} 行）· ${LOG_ROTATION_SUMMARY}`
      : `显示 ${visibleLines.length} / ${MAX_LOG_LINES} 行 · ${LOG_ROTATION_SUMMARY}`;

  const isEmpty = visibleLines.length === 0;

  return (
    <section
      className={`panel log-panel ${isEmpty ? "is-empty" : ""}`}
      aria-labelledby={`${role}-logs`}
    >
      <div className="panel-heading">
        <div className="log-title">
          <h2 id={`${role}-logs`}>日志</h2>
          <span className={`stream-status ${connected ? "connected" : ""}`}>
            {active ? (connected ? "实时" : "连接中") : "未运行"}
          </span>
        </div>
        <div className="log-tools">
          {!following && !isEmpty && (
            <button
              type="button"
              className={`button log-action ${hasNew ? "highlight" : ""}`}
              onClick={followBottom}
            >
              {hasNew ? "有新日志 · 跳到最新 ↓" : "跳到最新 ↓"}
            </button>
          )}
          {clearedAnchor !== null && (
            <button
              type="button"
              className="button log-action"
              onClick={restoreView}
            >
              恢复全部 ({lines.length})
            </button>
          )}
          <button
            type="button"
            className="button log-action"
            disabled={isEmpty}
            onClick={clearView}
          >
            清空显示
          </button>
        </div>
      </div>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      <pre
        ref={containerRef}
        className={`log-content ${isEmpty ? "is-empty" : ""}`}
        onScroll={onScroll}
      >
        {visibleText
          ? visibleText
          : clearedAnchor !== null
            ? "已清空当前显示，等待新日志…"
            : "暂无日志"}
      </pre>
      <div className="log-footer">
        <span>{limitText}</span>
        <span>关闭或断开日志不会停止服务或任务。</span>
      </div>
    </section>
  );
}
