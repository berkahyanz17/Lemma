import { useEffect, useState } from "react";
import { call, inTauri, on } from "../lib/bridge";
import type { VlcLink } from "../lib/types";

/**
 * How VLC's web interface answers: "ok", "password" (something answered but wants another
 * password) or "down" (nothing there). In a plain browser, `?vlc=password` fakes the middle one.
 */
export function useVlcLink(): VlcLink {
  const [link, setLink] = useState<VlcLink>(() => {
    if (inTauri) return "down";
    const q = new URLSearchParams(window.location.search).get("vlc");
    return q === "password" || q === "down" ? q : "ok";
  });

  useEffect(() => {
    if (!inTauri) return;
    let stale = false;
    call<VlcLink>("vlc_link").then((l) => {
      if (!stale && l) setLink(l);
    });
    const off = on<VlcLink>("vlc://link", setLink);
    return () => {
      stale = true;
      off();
    };
  }, []);

  return link;
}
