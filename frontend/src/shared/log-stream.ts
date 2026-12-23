export const MAX_LOG_LINES = 200;
export const LOG_ROTATION_SUMMARY = "容器日志单文件 5 MB × 2 轮转";
export const BOTTOM_THRESHOLD_PX = 24;

export type ScrollMetrics = {
  scrollHeight: number;
  scrollTop: number;
  clientHeight: number;
};

export function isNearBottom(
  metrics: ScrollMetrics,
  threshold = BOTTOM_THRESHOLD_PX,
): boolean {
  if (metrics.scrollHeight <= metrics.clientHeight) return true;
  return (
    metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight <= threshold
  );
}

/**
 * Computes lines produced after a view-level clear against a sliding-window log
 * snapshot by matching the longest suffix of the cleared snapshot with a prefix
 * of the latest snapshot.
 */
export function visibleLinesAfterClear(
  lines: readonly string[],
  anchor: readonly string[] | null,
): string[] {
  if (!anchor || anchor.length === 0) return [...lines];
  const maxOverlap = Math.min(anchor.length, lines.length);
  for (let overlap = maxOverlap; overlap > 0; overlap--) {
    const start = anchor.length - overlap;
    let matched = true;
    for (let i = 0; i < overlap; i++) {
      if (anchor[start + i] !== lines[i]) {
        matched = false;
        break;
      }
    }
    if (matched) return lines.slice(overlap);
  }
  return [...lines];
}
