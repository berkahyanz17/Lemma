import { useEffect, useState } from "react";
import { call, inTauri, on } from "../lib/bridge";
import type { Cover } from "../lib/types";

// Browser demo only: the second fake track has no embedded art, so it gets a "web" cover.
const DEMO_COVER =
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="#1fa37a"/><circle cx="32" cy="32" r="18" fill="#0b3d2e"/><circle cx="32" cy="32" r="5" fill="#1fa37a"/></svg>`,
  );

/** Cover art for the given track when the player has none, else null (not found, still loading, disabled). */
export function useCover(trackKey: string): string | null {
  const [latest, setLatest] = useState<Cover | null>(null);

  useEffect(() => {
    if (!inTauri) return;
    let stale = false;
    // The event may have fired before this component mounted.
    call<Cover | null>("get_cover").then((c) => {
      if (!stale && c) setLatest(c);
    });
    const off = on<Cover>("cover://update", setLatest);
    return () => {
      stale = true;
      off();
    };
  }, []);

  if (!inTauri) return trackKey === "demo2" ? DEMO_COVER : null;
  // An empty `art` is the native side taking a cover down (see cover/coverwork.rs).
  return latest && latest.key === trackKey && latest.art ? latest.art : null;
}
