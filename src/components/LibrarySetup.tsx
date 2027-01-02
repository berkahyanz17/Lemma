import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import { call } from "../lib/bridge";
import type { LibraryInfo } from "../lib/types";

const WINDOWS = navigator.userAgent.includes("Windows");
const SEP = WINDOWS ? "\\" : "/";

/** Where Lemma keeps downloaded lyrics and covers: asked on first launch, changeable from the tray. */
export function LibrarySetup({ onClose }: { onClose: () => void }) {
  const [info, setInfo] = useState<LibraryInfo | null>(null);
  const [path, setPath] = useState("");
  const [problem, setProblem] = useState("");
  const [picking, setPicking] = useState(false);

  useEffect(() => {
    void call<LibraryInfo>("library_get").then((i) => {
      if (!i) return;
      setInfo(i);
      if (i.root) setPath(i.root);
    });
  }, []);

  const browse = async () => {
    setPicking(true);
    const picked = await call<string | null>("pick_folder");
    setPicking(false);
    if (picked) {
      setPath(picked);
      setProblem("");
    }
  };

  const save = async (e: FormEvent) => {
    e.preventDefault();
    const refused = await call<string | null>("library_set", { root: path });
    if (refused) setProblem(refused);
    else onClose();
  };

  const skip = async () => {
    // The first time, skipping is remembered so the question isn't asked again at every start.
    if (info && !info.asked) await call("library_set", { root: null });
    onClose();
  };

  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") void skip();
  };

  const target = path.trim().replace(/^"|"$/g, "").replace(/[\\/]+$/, "");
  const unreachable = info?.root && !info.reachable && path === info.root;
  const status = problem
    ? problem
    : unreachable
      ? "That folder isn't reachable right now (is the drive plugged in?)."
      : target
        ? `Lyrics and covers will be saved in ${target}${SEP}Lemmabase`
        : "";

  return (
    <form className="setup" onSubmit={save} onKeyDown={onKey}>
      <div className="setup-head">
        <div className="title">Library folder</div>
        <button type="button" className="quit" onClick={() => void skip()} aria-label="Close" title="Close">
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden>
            <path d="M6 6l12 12M18 6 6 18" />
          </svg>
        </button>
      </div>
      <p className="steps plain">
        Lemma keeps the lyrics and covers it downloads in a <b>Lemmabase</b> folder inside the folder you pick, for
        example your music folder. Songs saved from Spotify or YouTube Music (if you turn that on) go in a <b>Downloaded</b> folder next to it. You can change it later from the tray icon.
      </p>
      <div className="fields">
        <label className="grow">
          Folder
          <input
            value={path}
            spellCheck={false}
            placeholder={WINDOWS ? "E:\\Music" : "/home/you/Music"}
            onChange={(e) => {
              setPath(e.target.value);
              setProblem("");
            }}
            aria-label="Library folder"
          />
        </label>
        <button type="button" className="save ghost" onClick={() => void browse()} disabled={picking}>
          {picking ? "..." : "Browse"}
        </button>
      </div>
      <div className={problem || unreachable ? "status bad" : "status good"} role="status">
        {status}
      </div>
      <div className="actions">
        <button type="button" className="save ghost" onClick={() => void skip()}>
          {info?.asked ? "Cancel" : "Skip"}
        </button>
        <button type="submit" className="save">
          Save
        </button>
      </div>
    </form>
  );
}
