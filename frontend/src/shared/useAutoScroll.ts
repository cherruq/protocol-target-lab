import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { BOTTOM_THRESHOLD_PX, isNearBottom } from "./log-stream";

export function useAutoScroll<T extends HTMLElement>(
  contentKey: string | number,
) {
  const containerRef = useRef<T | null>(null);
  const followingRef = useRef(true);
  const [following, setFollowing] = useState(true);
  const [hasNew, setHasNew] = useState(false);
  const lastContentKey = useRef(contentKey);

  const followBottom = useCallback(() => {
    followingRef.current = true;
    setFollowing(true);
    setHasNew(false);
    const el = containerRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, []);

  const onScroll = useCallback(() => {
    const el = containerRef.current;
    if (!el) return;
    if (isNearBottom(el, BOTTOM_THRESHOLD_PX)) {
      if (!followingRef.current) {
        followingRef.current = true;
        setFollowing(true);
      }
      setHasNew(false);
    } else if (followingRef.current) {
      followingRef.current = false;
      setFollowing(false);
    }
  }, []);

  useLayoutEffect(() => {
    const changed = lastContentKey.current !== contentKey;
    lastContentKey.current = contentKey;
    const el = containerRef.current;
    if (followingRef.current) {
      if (el) {
        el.scrollTop = el.scrollHeight;
      }
      return;
    }
    if (changed) {
      setHasNew(true);
    }
  }, [contentKey]);

  return { containerRef, following, hasNew, onScroll, followBottom };
}
