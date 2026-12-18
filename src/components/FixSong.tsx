import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { call } from "../lib/bridge";
import type { Candidate, FixInfo, FixSearch } from "../lib/types";

/** "Artist Title" for the search box, without the junk rips put around it. */
function suggest(info: FixInfo): string {
  return `${info.artist} ${info.title}`
    .replace(/\.(mp3|flac|m4a|wav|ogg|opus|aac)$/i, "")
    .replace(/[(\[][^)\]]*(official|lyric|lirik|video|audio|hd|hq)[^)\]]*[)\]]/gi, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function length(s: number): string {
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/**
 * "Fix this song": the lyrics or cover Lemma found are for another song. Search LRCLIB, click the
 * right one, and Lemma looks the track up as that song from now on (also after a restart).
 */
export function FixSong({ onClose, onDone }: { onClose: () => void; onDone: (title: string, detail: string) => void }) {
  const [info, setInfo] = useState<FixInfo | null>(null);
  const [text, setText] = useState("");
  const [items, setItems] = useState<Candidate[]>([]);
  const [status, setStatus] = useState("");
  const [bad, setBad] = useState(false);
  const [busy, setBusy] = useState(false);
  const run = useRef(0); // a newer search replaces an older one that is still on its way

  const search = async (q: string) => {
    const mine = ++run.current;
    if (!q.trim()) {
      setItems([]);
      setStatus("");
      return;
    }
    setBusy(true);
    setBad(false);
    setStatus("Searching...");
    const reply = await call<FixSearch>("fix_search", { query: q });
    if (mine !== run.current) return;
    setBusy(false);
    if (!reply || reply.error) {
      setItems([]);
      setBad(true);
      setStatus(reply?.error ?? "Couldn't search.");
      return;
    }
    setItems(reply.items);
    setStatus(reply.items.length ? "" : "No songs found. Try fewer words, or just the title.");
  };

  useEffect(() => {
    let stale = false;
    void call<FixInfo>("fix_info").then((i) => {
      if (stale) return;
      if (!i || !i.playing) {
        setBad(true);
        setStatus("Nothing is playing.");
        return;
      }
      setInfo(i);
      const q = suggest(i);
      setText(q);
      void search(q);
    });
    return () => {
      stale = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    void search(text);
  };

  const choose = async (c: Candidate) => {
    const refused = await call<string | null>("fix_pick", {
      pick: { title: c.title, artist: c.artist, album: c.album, durationS: c.durationS },
    });
    if (refused) {
      setBad(true);
      setStatus(refused);
      return;
    }
    onDone("Using your pick", `${c.artist} - ${c.title}`);
    onClose();
  };

  const automatic = async () => {
    const refused = await call<string | null>("fix_pick", { pick: null });
    if (refused) {
      setBad(true);
      setStatus(refused);
      return;
    }
    onDone("Back to automatic", "Lemma will guess this song again");
    onClose();
  };

  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") onClose();
  };

  return (
    <form className="setup fix" onSubmit={submit} onKeyDown={onKey}>
      <div className="setup-head">
        <div className="title">Fix this song</div>
        <div className="fix-head-actions">
          {info?.picked && (
            <button type="button" className="fix-auto" onClick={() => void automatic()} title="Forget your pick and let Lemma guess">
              Use automatic
            </button>
          )}
          <button type="button" className="quit" onClick={onClose} aria-label="Close" title="Close">
            <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden>
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
        </div>
      </div>
      <div className="fields">
        <label className="grow">
          <input
            value={text}
            spellCheck={false}
            placeholder="Artist and title"
            onChange={(e) => setText(e.target.value)}
            aria-label="Search for the right song"
            autoFocus
          />
        </label>
        <button type="submit" className="save" disabled={busy || !info}>
          Search
        </button>
      </div>
      <div className="fix-list" role="list">
        {items.map((c, i) => (
          <button type="button" className="fix-row" role="listitem" key={`${c.artist}|${c.title}|${c.album}|${i}`} onClick={() => void choose(c)}>
            <span className="fix-main">
              <span className="fix-title">{c.title}</span>
              <span className="fix-sub">
                {c.artist}
                {c.album ? ` · ${c.album}` : ""}
              </span>
            </span>
            <span className="fix-meta">
              {c.synced && <span className="fix-synced">synced</span>}
              {c.durationS > 0 && <span>{length(c.durationS)}</span>}
            </span>
          </button>
        ))}
      </div>
      <div className={bad ? "status bad" : "status"} role="status">
        {status}
      </div>
    </form>
  );
}
