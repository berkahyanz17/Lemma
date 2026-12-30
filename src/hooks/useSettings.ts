import { useEffect, useState } from "react";
import { call, inTauri, on } from "../lib/bridge";
import type { Settings } from "../lib/types";

const DEFAULTS: Settings = { lyrics: true, covers: true, visualizer: true, lyricsOffsetMs: 0, clock: true, upNext: true, downloads: false, queueIsland: true, identifyIsland: true, align: "center", clickThrough: false, theme: "default", coverMode: "original", bgFile: null, bgOpacity: 70, bgDim: 35, bgBlur: 0, bgFit: "fill", volumeHintSeen: inTauri };

/** Settings changed from the tray take effect immediately. */
export function useSettings(): Settings {
  const [settings, setSettings] = useState<Settings>(DEFAULTS);

  useEffect(() => {
    if (!inTauri) return;
    let stale = false;
    call<Settings>("get_settings").then((s) => {
      if (!stale && s) setSettings(s);
    });
    const off = on<Settings>("settings://changed", setSettings);
    return () => {
      stale = true;
      off();
    };
  }, []);

  return settings;
}
