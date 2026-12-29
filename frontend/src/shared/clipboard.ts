export const CLIPBOARD_COPY_ERROR = "无法自动复制，请手动选择复制";

// Non-HTTPS LAN origins (e.g. http://192.168.x.x:18000/) do not expose
// navigator.clipboard or reject clipboard.writeText(). Keep this legacy
// execCommand("copy") fallback so LAN users can still copy commands, and do
// not remove or simplify it into a silent catch.
function copyWithExecCommand(text: string): boolean {
  if (
    typeof document === "undefined" ||
    !document.body ||
    typeof document.createElement !== "function" ||
    typeof document.execCommand !== "function"
  ) {
    return false;
  }
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.setAttribute("readonly", "");
  textarea.style.position = "fixed";
  textarea.style.top = "-9999px";
  textarea.style.left = "-9999px";
  textarea.style.opacity = "0";
  const previouslyFocused =
    typeof HTMLElement !== "undefined" &&
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null;
  document.body.appendChild(textarea);
  try {
    textarea.focus?.({ preventScroll: true });
    textarea.select();
    textarea.setSelectionRange?.(0, text.length);
    return document.execCommand("copy") === true;
  } catch {
    return false;
  } finally {
    textarea.remove();
    previouslyFocused?.focus?.({ preventScroll: true });
  }
}

export async function copyTextToClipboard(text: string): Promise<void> {
  if (
    typeof navigator !== "undefined" &&
    navigator.clipboard &&
    typeof navigator.clipboard.writeText === "function"
  ) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // Fall back to execCommand("copy") when the async Clipboard API is
      // unavailable or denied (such as non-HTTPS LAN origins).
    }
  }
  if (copyWithExecCommand(text)) {
    return;
  }
  throw new Error(CLIPBOARD_COPY_ERROR);
}
