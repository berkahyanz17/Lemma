import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import { call } from "../lib/bridge";
import type { VlcLink } from "../lib/types";

const STATUS: Record<VlcLink, string> = {
  ok: "Connected to VLC.",
  password: "VLC's web interface wants a different password.",
  down: "No answer from VLC on this port. Is VLC running with the Web interface on?",
};

/** Time the form waits for the new settings to be tried before it reports what it sees. */
const CHECK_MS = 1800;

/** The VLC password and port, without editing config.json by hand. */
export function VlcSetup({ link, onClose }: { link: VlcLink; onClose: () => void }) {
  const [port, setPort] = useState("8080");
  const [password, setPassword] = useState("");
  const [problem, setProblem] = useState("");
  const [checking, setChecking] = useState(false);

  useEffect(() => {
    void call<number>("vlc_port").then((p) => {
      if (p) setPort(String(p));
    });
  }, []);

  useEffect(() => {
    if (!checking) return;
    const t = window.setTimeout(() => setChecking(false), CHECK_MS);
    return () => window.clearTimeout(t);
  }, [checking]);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    const refused = await call<string | null>("vlc_save", { port: Number(port), password });
    setProblem(refused ?? "");
    if (refused == null) setChecking(true);
  };

  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") onClose();
  };

  return (
    <form className="setup" onSubmit={save} onKeyDown={onKey}>
      <div className="setup-head">
        <div className="title">VLC setup</div>
        <button type="button" className="quit" onClick={onClose} aria-label="Close" title="Close">
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden>
            <path d="M6 6l12 12M18 6 6 18" />
          </svg>
        </button>
      </div>
      <ol className="steps">
        <li>In VLC: Tools, Preferences, Show settings: All, Interface, Main interfaces: tick Web.</li>
        <li>Main interfaces, Lua: set a Lua HTTP password.</li>
        <li>Restart VLC, then enter that password here.</li>
      </ol>
      <div className="fields">
        <label>
          Port
          <input
            className="port"
            inputMode="numeric"
            value={port}
            onChange={(e) => setPort(e.target.value.replace(/\D/g, "").slice(0, 5))}
            aria-label="VLC web interface port"
          />
        </label>
        <label className="grow">
          Password
          <input
            type="password"
            value={password}
            autoComplete="off"
            spellCheck={false}
            placeholder="Lua HTTP password"
            onChange={(e) => setPassword(e.target.value)}
            aria-label="VLC Lua HTTP password"
          />
        </label>
        <button type="submit" className="save">
          Save
        </button>
      </div>
      <div className={problem || link !== "ok" ? "status bad" : "status good"} role="status">
        {problem || (checking ? "Saved. Checking..." : STATUS[link])}
      </div>
    </form>
  );
}
