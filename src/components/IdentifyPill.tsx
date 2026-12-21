import { useEffect, useRef, type CSSProperties } from "react";
import { call, on } from "../lib/bridge";
import { IDENTIFY_SIZE } from "../lib/layout";
import type { IdentifyState } from "../lib/types";
import { Art } from "./parts";
import logo from "../assets/lemma-lemon.png";

/** Which of the island's views the state calls for. */
export function identifyView(s: IdentifyState): keyof typeof IDENTIFY_SIZE {
  if (s.phase === "match") return s.prompt ? "question" : "result";
  if (s.phase === "nomatch" || s.phase === "error" || s.phase === "nokey" || s.message) return "text";
  return "tools";
}

/** How long a press has to last to count as a long press (auto mode). Keep in step with the ring fill in identify.css. */
const HOLD_MS = 500;

/** The round Identify button (a sound wave and a note, not the logo): tap = identify once, hold = auto mode. */
export function IdentifyDot({ state, tip, desc = "" }: { state: IdentifyState; tip: string; desc?: string }) {
  const root = useRef<HTMLButtonElement>(null);
  const timer = useRef<number | undefined>(undefined);
  const held = useRef(false);
  const busy = state.phase === "listening" || state.phase === "matching";

  // The rings follow the loudness. It arrives about 40 times a second, so it goes straight to a CSS variable.
  useEffect(() => {
    if (!busy) return;
    return on<number>("identify://level", (v) => root.current?.style.setProperty("--lvl", String(v)));
  }, [busy]);

  const press = () => {
    held.current = false;
    root.current?.classList.add("holding");
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      held.current = true;
      root.current?.classList.remove("holding");
      void (state.auto ? call("identify_stop") : call("identify_start", { auto: true }));
    }, HOLD_MS);
  };
  const release = () => {
    window.clearTimeout(timer.current);
    root.current?.classList.remove("holding");
  };
  const lift = () => {
    const wasLong = held.current;
    release();
    if (wasLong) return;
    // A tap: cancel what is running (a listening, or auto mode), else listen once.
    void (busy || state.auto ? call("identify_stop") : call("identify_start", { auto: false }));
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);

  return (
    <button
      ref={root}
      type="button"
      className={`id-dot${busy ? " busy" : ""}${state.auto ? " auto" : ""}`}
      style={{ "--secs": `${state.listenSecs}s` } as CSSProperties}
      onPointerDown={press}
      onPointerUp={lift}
      onPointerLeave={release}
      onPointerCancel={release}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          void (busy || state.auto ? call("identify_stop") : call("identify_start", { auto: false }));
        }
      }}
      data-tip={tip}
      data-desc={desc}
      aria-label="Identify the song that is playing"
    >
      <span className="id-ring r1" />
      <span className="id-ring r2" />
      <span className="id-ring r3" />
      {busy && (
        <svg className="id-arc" viewBox="0 0 62 62" aria-hidden>
          <circle key={state.phase === "listening" ? "go" : "done"} cx="31" cy="31" r="28" />
        </svg>
      )}
      <span className="id-fill" />
      <svg className="id-logo" viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
        <path d="M3 10v4M6.5 7v10M10 9.5v5" />
        <path d="M18 14.5V5l3.5-1" />
        <circle cx="15.7" cy="15" r="2.3" fill="currentColor" />
      </svg>
      {state.auto && <span className="id-auto">AUTO</span>}
    </button>
  );
}

/** A short word instead of the button: "No match", "Nothing playing", "Set up key". */
export function IdentifyText({ state, onSetup }: { state: IdentifyState; onSetup: () => void }) {
  const text = state.message || (state.phase === "nokey" ? "Set up Identify" : "");
  const inner = (
    <>
      <img className="id-logo small" src={logo} alt="" draggable={false} />
      <span className="id-text">{text}</span>
    </>
  );
  return state.phase === "nokey" ? (
    <button type="button" className="id-row" onClick={onSetup} title="Identify songs from your own library, or add a free key">
      {inner}
    </button>
  ) : (
    <div className={`id-row${state.phase === "nomatch" ? " shake" : ""}`} role="status">
      {inner}
    </div>
  );
}

/** The match: cover, title and artist, and the "Download?" question while it is open. */
export function IdentifyResult({ state }: { state: IdentifyState }) {
  const f = state.found;
  if (!f) return null;
  return (
    <div className={`id-result${state.prompt ? " asking" : ""}`}>
      <div className="id-found">
        <Art src={f.art} size={46} radius={14} />
        <div className="meta">
          <div className="title">{f.title}</div>
          <div className="artist">{[f.artist || f.album, f.source === "library" ? "your library" : f.source === "guess" ? "AI guess" : ""].filter(Boolean).join(" · ")}</div>
        </div>
      </div>
      {state.prompt && (
        <div className="id-ask">
          <span>Download?</span>
          <button type="button" className="id-yes" onClick={() => void call("identify_download")}>
            Save
          </button>
          <button type="button" className="id-no" onClick={() => void call("identify_dismiss")}>
            No
          </button>
        </div>
      )}
    </div>
  );
}
