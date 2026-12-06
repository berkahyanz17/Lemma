import { useEffect, useState } from "react";

/** "17:34" or "5:34 PM", in the system's locale. */
export function formatClock(d: Date): string {
  return d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
}

/** The current time as text, refreshed on the minute (no polling in between). */
export function useClock(enabled: boolean): string {
  const [text, setText] = useState(() => formatClock(new Date()));
  useEffect(() => {
    if (!enabled) return;
    let timer: number | undefined;
    const tick = () => {
      const now = new Date();
      setText(formatClock(now));
      timer = window.setTimeout(tick, 60_000 - (now.getSeconds() * 1000 + now.getMilliseconds()) + 50);
    };
    tick();
    return () => window.clearTimeout(timer);
  }, [enabled]);
  return text;
}
