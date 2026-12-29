import { useEffect, useRef, useState } from "react";
import { CLIPBOARD_COPY_ERROR, copyTextToClipboard } from "./clipboard.ts";

export type CommandItem =
  | string
  | {
      label?: string;
      command: string;
      buttonLabel?: string;
    };

type CopyFeedback =
  | { key: string; state: "copied"; announcement: string }
  | { key: string; state: "failed"; message: string }
  | null;

export default function CommandList({
  commands,
  className,
}: {
  commands: readonly CommandItem[];
  className?: string;
}) {
  const [feedback, setFeedback] = useState<CopyFeedback>(null);
  const timerRef = useRef<number | null>(null);
  const mountedRef = useRef(true);
  const seqRef = useRef(0);

  const items = commands.map((entry, index) => {
    const item =
      typeof entry === "string"
        ? { label: undefined, command: entry, buttonLabel: "复制" }
        : {
            label: entry.label,
            command: entry.command,
            buttonLabel: entry.buttonLabel ?? "复制",
          };
    return {
      ...item,
      key: `${index}:${item.label ?? ""}:${item.command}`,
    };
  });
  const activeKeys = new Set(items.map((item) => item.key));
  const feedbackStillActive =
    feedback !== null && activeKeys.has(feedback.key);
  const visibleFeedback = feedbackStillActive ? feedback : null;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    if (feedback !== null && !feedbackStillActive) {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      setFeedback(null);
    }
  }, [feedback, feedbackStillActive]);

  if (items.length === 0) return null;

  async function handleCopy(key: string, text: string, label?: string) {
    const seq = ++seqRef.current;
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    try {
      await copyTextToClipboard(text);
      if (!mountedRef.current || seq !== seqRef.current) return;
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      setFeedback({
        key,
        state: "copied",
        announcement: label ? `已复制${label}` : "已复制命令",
      });
      timerRef.current = window.setTimeout(() => {
        if (!mountedRef.current || seq !== seqRef.current) return;
        setFeedback((current) => (current?.key === key ? null : current));
        timerRef.current = null;
      }, 1800);
    } catch (cause) {
      if (!mountedRef.current || seq !== seqRef.current) return;
      const message =
        cause instanceof Error && cause.message
          ? cause.message
          : CLIPBOARD_COPY_ERROR;
      setFeedback({ key, state: "failed", message });
    }
  }

  return (
    <div
      className={
        className ? `shared-command-block ${className}` : "shared-command-block"
      }
    >
      <ul className="shared-command-list">
        {items.map((item) => {
          const copied =
            visibleFeedback?.key === item.key &&
            visibleFeedback.state === "copied";
          const failed =
            visibleFeedback?.key === item.key &&
            visibleFeedback.state === "failed";
          return (
            <li key={item.key} className="shared-command-item">
              {item.label && (
                <span className="shared-command-label">{item.label}</span>
              )}
              <div className="shared-command-row">
                <code>{item.command}</code>
                <button
                  type="button"
                  className={`button shared-command-copy${copied ? " is-copied" : failed ? " is-failed" : ""}`}
                  aria-label={
                    item.label
                      ? `复制${item.label}`
                      : `复制命令：${item.command}`
                  }
                  onClick={() => void handleCopy(item.key, item.command, item.label)}
                >
                  {copied ? "已复制" : failed ? "复制失败" : item.buttonLabel}
                </button>
              </div>
            </li>
          );
        })}
      </ul>
      <span className="sr-only" role="status" aria-live="polite">
        {visibleFeedback?.state === "copied"
          ? visibleFeedback.announcement
          : ""}
      </span>
      {visibleFeedback?.state === "failed" && (
        <p className="inline-error shared-command-error" role="alert">
          {visibleFeedback.message}
        </p>
      )}
    </div>
  );
}
