import { useCallback, useState } from "react";

/** useState that survives restarts via localStorage. Falls back to plain state if storage is unavailable. */
export function usePersisted(key: string, initial: boolean): [boolean, (v: boolean) => void] {
  const [value, setValue] = useState<boolean>(() => {
    try {
      const raw = window.localStorage.getItem(key);
      return raw === null ? initial : raw === "1";
    } catch {
      return initial;
    }
  });
  const set = useCallback(
    (v: boolean) => {
      setValue(v);
      try {
        window.localStorage.setItem(key, v ? "1" : "0");
      } catch {
        /* storage blocked: the setting just lasts for this session */
      }
    },
    [key],
  );
  return [value, set];
}
