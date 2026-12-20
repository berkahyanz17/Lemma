import { useEffect, useMemo, useRef } from "react";
import { on } from "../lib/bridge";
import { hashStr, makeGame, type GameId, type Palette } from "../lib/games";

/** A click right after "game over" is ignored for this long, so a late jump doesn't restart at once. */
const RETRY_LOCK_MS = 350;

function readBest(id: string, key: string): number {
  try {
    return Number(localStorage.getItem(`lemma.best.${id}.${key}`)) || 0;
  } catch {
    return 0;
  }
}
function saveBest(id: string, key: string, score: number) {
  try {
    localStorage.setItem(`lemma.best.${id}.${key}`, String(score));
  } catch {
    /* no storage: the best just isn't kept */
  }
}

/**
 * One game on a canvas. The loop runs only while the game is running, on show and not paused. It pauses when
 * the cursor leaves the game, when the island is not on show any more, or when a Lemma hotkey is pressed;
 * a click resumes it. The best score is kept per song.
 */
export function GameHost({ id, songKey, shown, onClose }: { id: GameId; songKey: string; shown: boolean; onClose: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const game = useMemo(() => makeGame(id), [id]);
  const seed = useMemo(() => hashStr(songKey || "lemma"), [songKey]);
  const st = useRef({ paused: false, best: 0, overAt: 0, raf: 0, last: 0 });
  const probe = useRef<HTMLSpanElement | null>(null);

  const palette = (): Palette => {
    const el = canvas.current;
    const fgRaw = el ? getComputedStyle(el).getPropertyValue("--fg").trim() : "";
    const fg = /^\d+\s+\d+\s+\d+$/.test(fgRaw) ? fgRaw : "255 255 255";
    let accent = "#f7d94c";
    if (probe.current) {
      const c = getComputedStyle(probe.current).color;
      if (c) accent = c;
    }
    return { fg: (a) => `rgb(${fg} / ${a})`, accent, lemon: "#f7d94c", lemonDark: "#c9a227" };
  };

  const draw = () => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx) return;
    const dpr = window.devicePixelRatio || 1;
    // Compare both sides: a canvas starts at 300x150, so at 125% a 240-wide game would keep the default height.
    const bw = Math.round(game.w * dpr);
    const bh = Math.round(game.h * dpr);
    if (el.width !== bw || el.height !== bh) {
      el.width = bw;
      el.height = bh;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, game.w, game.h);
    const pal = palette();
    game.draw(ctx, pal);
    // The score and the best, and a line about what a click does now.
    ctx.font = "600 13px system-ui, sans-serif";
    ctx.textBaseline = "top";
    ctx.fillStyle = pal.fg(0.9);
    ctx.textAlign = "left";
    ctx.fillText(`${game.name}  ${game.score}`, 16, 12);
    ctx.textAlign = "right";
    ctx.fillStyle = pal.fg(0.5);
    ctx.fillText(`Best ${st.current.best}`, game.w - 40, 12);
    const msg =
      game.phase === "ready" ? "Click to play" : game.phase === "over" ? "Game over: click to retry" : st.current.paused ? "Paused: click to resume" : "";
    if (msg) {
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.font = "600 14px system-ui, sans-serif";
      const w = ctx.measureText(msg).width + 28;
      ctx.fillStyle = "rgba(0,0,0,0.55)";
      ctx.beginPath();
      ctx.roundRect((game.w - w) / 2, game.h / 2 - 16, w, 32, 16);
      ctx.fill();
      ctx.fillStyle = "#fff";
      ctx.fillText(msg, game.w / 2, game.h / 2 + 1);
    }
  };

  const stop = () => {
    window.cancelAnimationFrame(st.current.raf);
    st.current.raf = 0;
  };
  const frame = (t: number) => {
    const s = st.current;
    const dt = Math.min(0.05, (t - s.last) / 1000);
    s.last = t;
    game.step(dt);
    if (game.phase === "over") {
      s.overAt = t;
      if (game.score > s.best) {
        s.best = game.score;
        saveBest(id, songKey, game.score);
      }
    }
    draw();
    s.raf = game.phase === "running" ? window.requestAnimationFrame(frame) : 0;
  };
  const kick = () => {
    stop();
    st.current.last = performance.now();
    st.current.raf = window.requestAnimationFrame(frame);
  };
  const pause = () => {
    if (game.phase === "running" && !st.current.paused) {
      st.current.paused = true;
      stop();
      draw();
    }
  };

  // A new game or song: back to the start screen.
  useEffect(() => {
    stop();
    game.reset(seed);
    st.current.paused = false;
    st.current.best = readBest(id, songKey);
    draw();
    return stop;
  }, [game, seed]); // eslint-disable-line react-hooks/exhaustive-deps

  // Off show means paused; and any Lemma hotkey pauses.
  useEffect(() => {
    if (!shown) pause();
  }, [shown]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => on<string>("lemma://hotkey", pause), []); // eslint-disable-line react-hooks/exhaustive-deps

  const onPointerDown = () => {
    const s = st.current;
    if (game.phase === "running" && s.paused) {
      s.paused = false;
      kick();
      return;
    }
    if (game.phase === "over") {
      if (performance.now() - s.overAt < RETRY_LOCK_MS) return;
      game.reset(seed);
    }
    game.press();
    s.paused = false;
    if (game.phase === "running") kick();
    else draw();
  };

  return (
    <div className="game" onPointerLeave={pause}>
      <canvas ref={canvas} style={{ width: game.w, height: game.h }} onPointerDown={onPointerDown} />
      <span ref={probe} className="game-probe" aria-hidden />
      <button type="button" className="game-x" onClick={onClose} title="Back to the games" aria-label="Back to the games">
        ×
      </button>
    </div>
  );
}
