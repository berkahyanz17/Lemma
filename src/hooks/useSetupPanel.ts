import { useCallback, useEffect, useState } from "react";
import { call, on } from "../lib/bridge";
import type { SetupKind } from "../lib/mode";
import type { LibraryInfo } from "../lib/types";

/** The setup forms (VLC password, library folder, Fix this song, Identify key): which one is open. */
export function useSetupPanel() {
  const [open, setOpen] = useState(false);
  const [kind, setKind] = useState<SetupKind>("vlc");

  // The tray's setup items.
  useEffect(
    () =>
      on<string | null>("lemma://setup", (k) => {
        setKind(k === "library" ? "library" : k === "fix" ? "fix" : k === "identify" ? "identify" : "vlc");
        setOpen(true);
      }),
    [],
  );

  // First launch: ask where the library lives (once; skipping is remembered).
  useEffect(() => {
    let stale = false;
    void call<LibraryInfo>("library_get").then((i) => {
      if (stale || !i || i.asked) return;
      setKind("library");
      setOpen(true);
    });
    return () => {
      stale = true;
    };
  }, []);

  // The form types text, so the overlay must be allowed to take keyboard focus while it is open.
  useEffect(() => {
    if (!open) return;
    void call("set_focusable", { on: true });
    return () => void call("set_focusable", { on: false });
  }, [open]);

  const openSetup = useCallback((k: SetupKind = "vlc") => {
    setKind(k);
    setOpen(true);
  }, []);
  const close = useCallback(() => setOpen(false), []);
  return { open, kind, openSetup, close };
}
