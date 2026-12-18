import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import { call } from "../lib/bridge";

/** The AudD token (identify what plays) and the AcoustID key (name VLC files), without editing config.json by hand. */
export function IdentifySetup({ onClose }: { onClose: () => void }) {
  const [token, setToken] = useState("");
  const [saved, setSaved] = useState(false);
  const [key, setKey] = useState("");
  const [keySaved, setKeySaved] = useState(false);
  const [problem, setProblem] = useState("");
  const [done, setDone] = useState(false);

  useEffect(() => {
    void call<boolean>("identify_token_set").then((s) => setSaved(Boolean(s)));
    void call<boolean>("acoustid_key_set").then((s) => setKeySaved(Boolean(s)));
  }, []);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    // Only the field that was typed in is sent, so saving one never clears the other.
    let refused: string | null = null;
    if (token !== "") {
      refused = (await call<string | null>("identify_token_save", { token })) ?? null;
      if (refused == null) {
        setSaved(token.trim() !== "");
        setToken("");
      }
    }
    if (refused == null && key !== "") {
      refused = (await call<string | null>("acoustid_key_save", { key })) ?? null;
      if (refused == null) {
        setKeySaved(key.trim() !== "");
        setKey("");
      }
    }
    setProblem(refused ?? (token === "" && key === "" ? "Nothing typed to save." : ""));
    if (refused == null && (token !== "" || key !== "")) setDone(true);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") onClose();
  };

  return (
    <form className="setup" onSubmit={save} onKeyDown={onKey}>
      <div className="setup-head">
        <div className="title">Identify setup</div>
        <button type="button" className="quit" onClick={onClose} aria-label="Close" title="Close">
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden>
            <path d="M6 6l12 12M18 6 6 18" />
          </svg>
        </button>
      </div>
      <ol className="steps">
        <li>Identify what plays: AudD token (free trial, then paid).</li>
        <li>Name VLC files: free AcoustID key (acoustid.org).</li>
        <li>Paste and Save. A single space removes one.</li>
      </ol>
      <div className="fields">
        <label className="grow">
          Token
          <input
            type="password"
            value={token}
            autoComplete="off"
            spellCheck={false}
            placeholder={saved ? "A token is saved" : "AudD API token"}
            onChange={(e) => setToken(e.target.value)}
            aria-label="AudD API token"
          />
        </label>
        <button type="submit" className="save">
          Save
        </button>
      </div>
      <div className="fields">
        <label className="grow">
          AcoustID key
          <input
            type="password"
            value={key}
            autoComplete="off"
            spellCheck={false}
            placeholder={keySaved ? "A key is saved" : "AcoustID application key"}
            onChange={(e) => setKey(e.target.value)}
            aria-label="AcoustID application key"
          />
        </label>
      </div>
      <div className={problem ? "status bad" : saved || keySaved ? "status good" : "status bad"} role="status">
        {problem || (done ? "Saved." : `${saved ? "Token saved" : "No token"}, ${keySaved ? "key saved" : "no key"}.`)}
      </div>
    </form>
  );
}
