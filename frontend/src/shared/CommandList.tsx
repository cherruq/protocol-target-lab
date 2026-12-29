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
  | { key: string; state: "copied" }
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

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  if (commands.length === 0) return null;

  async function handleCopy(key: string, text: string) {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    try {
      await copyTextToClipboard(text);
      setFeedback({ key, state: "copied" });
      timerRef.current = window.setTimeout(() => {
        setFeedback((current) => (current?.key === key ? null : current));
        timerRef.current = null;
      }, 1800);
    } catch (cause) {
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
        {commands.map((entry, index) => {
          const item =
            typeof entry === "string"
              ? { label: undefined, command: entry, buttonLabel: "复制" }
              : {
                  label: entry.label,
                  command: entry.command,
                  buttonLabel: entry.buttonLabel ?? "复制",
                };
          const key = `${index}:${item.label ?? ""}:${item.command}`;
          const copied =
            feedback?.key === key && feedback.state === "copied";
          const failed =
            feedback?.key === key && feedback.state === "failed";
          return (
            <li key={key} className="shared-command-item">
              {item.label && (
                <span className="shared-command-label">{item.label}</span>
              )}
              <div className="shared-command-row">
                <code>{item.command}</code>
                <button
                  type="button"
                  className={`button shared-command-copy${copied ? " is-copied" : failed ? " is-failed" : ""}`}
                  onClick={() => void handleCopy(key, item.command)}
                >
                  {copied ? "已复制" : failed ? "复制失败" : item.buttonLabel}
                </button>
              </div>
            </li>
          );
        })}
      </ul>
      {feedback?.state === "failed" && (
        <p className="inline-error shared-command-error" role="alert">
          {feedback.message}
        </p>
      )}
    </div>
  );
}
