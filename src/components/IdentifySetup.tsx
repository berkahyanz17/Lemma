import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import { call } from "../lib/bridge";

type Which = "acoustid" | "gemini";

/** Identify's optional keys. Songs in your own library are recognised with no key at all. */
export function IdentifySetup({ onClose }: { onClose: () => void }) {
  const [typed, setTyped] = useState<Record<Which, string>>({ acoustid: "", gemini: "" });
  const [saved, setSaved] = useState<Record<Which, boolean>>({ acoustid: false, gemini: false });
  const [problem, setProblem] = useState("");
  const [done, setDone] = useState(false);

  useEffect(() => {
    void call<boolean>("acoustid_key_set").then((s) => setSaved((o) => ({ ...o, acoustid: Boolean(s) })));
    void call<boolean>("gemini_key_set").then((s) => setSaved((o) => ({ ...o, gemini: Boolean(s) })));
  }, []);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    // Only typed fields are saved, so a stray Enter can never remove a key.
    const todo = (["acoustid", "gemini"] as Which[]).filter((k) => typed[k] !== "");
    if (todo.length === 0) {
      setProblem("Nothing typed to save.");
      return;
    }
    setProblem("");
    for (const k of todo) {
      const refused = (await call<string | null>(`${k}_key_save`, { key: typed[k] })) ?? null;
      if (refused != null) {
        setProblem(refused);
        return;
      }
      setSaved((o) => ({ ...o, [k]: typed[k].trim() !== "" }));
    }
    setTyped({ acoustid: "", gemini: "" });
    setDone(true);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") onClose();
  };
  const field = (k: Which, label: string) => (
    <label className="grow">
      {label}
      <input
        type="password"
        value={typed[k]}
        autoComplete="off"
        spellCheck={false}
        placeholder={saved[k] ? "A key is saved" : "Optional"}
        onChange={(e) => setTyped((o) => ({ ...o, [k]: e.target.value }))}
        aria-label={label}
      />
    </label>
  );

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
        <li>Songs in your VLC playlist and Downloaded folder are learned in the background: no key, nothing leaves the PC.</li>
        <li>AcoustID (acoustid.org/new-application): also names files, sends only a fingerprint.</li>
        <li>Gemini (free key, aistudio.google.com): a last-resort guess that sends a 15 s clip to Google. A space removes a key.</li>
      </ol>
      <div className="fields">
        {field("acoustid", "AcoustID key")}
        {field("gemini", "Gemini key")}
        <button type="submit" className="save">
          Save
        </button>
      </div>
      <div className={problem ? "status bad" : "status good"} role="status">
        {problem || (done ? "Saved." : saved.acoustid || saved.gemini ? "A key is saved." : "No keys, library only.")}
      </div>
    </form>
  );
}
