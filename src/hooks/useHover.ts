import { useCallback, useEffect, useRef, useState } from "react";
import { on } from "../lib/bridge";

/** Grace period before collapsing, so brushing the edge doesn't flicker. */
const LEAVE_DELAY_MS = 220;

/**
 * Is the cursor over an island? The window is click-through, so the webview can't see the cursor on its own:
 * the native side tracks it and tells us (`lemma://over`); the islands' own pointer events feed `setOver` too.
 */
export function useHover() {
  const [hover, setHover] = useState(false);
  const leaveTimer = useRef<number | undefined>(undefined);
  const setOver = useCallback((over: boolean) => {
    window.clearTimeout(leaveTimer.current);
    if (over) setHover(true);
    else leaveTimer.current = window.setTimeout(() => setHover(false), LEAVE_DELAY_MS);
  }, []);
  useEffect(() => on<boolean>("lemma://over", setOver), [setOver]);
  return { hover, setOver };
}
