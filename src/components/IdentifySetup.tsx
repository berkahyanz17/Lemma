import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import { call } from "../lib/bridge";

/** The free AcoustID key, without editing config.json by hand. Identify and "Name this file" both use it. */
export function IdentifySetup({ onClose }: { onClose: () => void }) {
  const [key, setKey] = useState("");
  const [saved, setSaved] = useState(false);
  const [problem, setProblem] = useState("");
  const [done, setDone] = useState(false);

  useEffect(() => {
    void call<boolean>("acoustid_key_set").then((s) => setSaved(Boolean(s)));
  }, []);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    // Saving with nothing typed does nothing, so a stray Enter can never remove the key.
    if (key === "") {
      setProblem("Nothing typed to save.");
      return;
    }
    const refused = (await call<string | null>("acoustid_key_save", { key })) ?? null;
    setProblem(refused ?? "");
    if (refused == null) {
      setSaved(key.trim() !== "");
      setKey("");
      setDone(true);
    }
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
        <li>Make a free key at acoustid.org/new-application.</li>
        <li>Paste it here and press Save. A single space removes it.</li>
        <li>Lemma sends only a fingerprint of the sound, never the audio.</li>
      </ol>
      <div className="fields">
        <label className="grow">
          AcoustID key
          <input
            type="password"
            value={key}
            autoComplete="off"
            spellCheck={false}
            placeholder={saved ? "A key is saved" : "AcoustID application key"}
            onChange={(e) => setKey(e.target.value)}
            aria-label="AcoustID application key"
          />
        </label>
        <button type="submit" className="save">
          Save
        </button>
      </div>
      <div className={problem ? "status bad" : saved ? "status good" : "status bad"} role="status">
        {problem || (done ? "Saved." : saved ? "A key is saved." : "No key yet.")}
      </div>
    </form>
  );
}
