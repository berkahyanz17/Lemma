import { useEffect, useState } from "react";
import { call, on } from "../lib/bridge";
import { IDENTIFY_IDLE, type IdentifyState } from "../lib/types";

/** The Identify island's state from the native side. */
export function useIdentify(): IdentifyState {
  const [state, setState] = useState<IdentifyState>(IDENTIFY_IDLE);
  useEffect(() => {
    let stale = false;
    void call<IdentifyState>("identify_state").then((s) => {
      if (!stale && s) setState(s);
    });
    const off = on<IdentifyState>("identify://state", setState);
    return () => {
      stale = true;
      off();
    };
  }, []);
  return state;
}
