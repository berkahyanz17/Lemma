import { useCallback, useEffect, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode, type WheelEvent } from "react";
import { motion } from "motion/react";
import { call, on } from "../lib/bridge";
import { hitOf, place } from "../lib/arrange";
import { CANVAS, IDENTIFY_SIZE, QUEUE_SIZE, SIZE, TOP, type Mode } from "../lib/layout";
import { appLabel, Art, Controls, upNextOf, type Toggles, Equalizer, LyricsBlock, PauseGlyph, PlainLyrics, Progress, QuitButton, FullLyricsButton } from "./parts";
import { usePersisted } from "../hooks/usePersisted";
import { useClock } from "../hooks/useClock";
import { useAccent } from "../hooks/useAccent";
import { useArt } from "../hooks/useArt";
import { isWebPlayer, LEMON } from "../lib/web";
import { useLyricIndex, useLyrics } from "../hooks/useLyrics";
import { useArrangement } from "../hooks/useArrangement";
import { useHotkeys } from "../hooks/useHotkeys";
import { useIdentify } from "../hooks/useIdentify";
import { useSettings } from "../hooks/useSettings";
import { useVlcLink } from "../hooks/useVlcLink";
import { FixSong } from "./FixSong";
import { IdentifyDot, IdentifyResult, IdentifyText, identifyView } from "./IdentifyPill";
import { IdentifySetup } from "./IdentifySetup";
import { LibrarySetup } from "./LibrarySetup";
import { QueueBig, QueueMini } from "./QueuePill";
import { VlcSetup } from "./VlcSetup";
import { useMedia, type MediaApi } from "../hooks/useMedia";
import type { LibraryInfo, Other, VlcLink } from "../lib/types";

const SPRING = { type: "spring", stiffness: 420, damping: 34, mass: 0.8 } as const;
/** How long the pill pops open on a new track or play/pause change. */
const PEEK_MS = 3400;
/** A paused pill stays visible this long, then tucks away. */
const PAUSE_LINGER_MS = 6000;
/** Grace period before collapsing, so brushing the edge doesn't flicker. */
const LEAVE_DELAY_MS = 220;
/** How long the "VLC wants a password" hint stays up when it first appears. */
const NOTICE_MS = 7000;
/** How long the "press again to quit" hint stays; keep in sync with QUIT_CONFIRM in shell/overlay.rs. */
const QUIT_HINT_MS = 3000;
/** How long a message from the native side (update check result) stays. */
const MESSAGE_MS = 6000;

/** A short message shown in the notice view instead of the usual content. */
interface Flash {
  icon: string;
  title: string;
  detail: string;
  ms: number;
}
/** The volume hint: how long the cursor rests before it, and how long it stays. */
const HINT_REST_MS = 2000;
const HINT_MS = 2500;
/** Wheel units per volume step. */
const WHEEL_NOTCH = 100;

export default function Lemma() {
  const media = useMedia();
  const { state, receivedAt, toggle, next, prev, seek } = media;
  const [hover, setHover] = useState(false);
  const [peek, setPeek] = useState(false);
  const [idle, setIdle] = useState(false);
  // Both are remembered between runs.
  const [pinned, setPinned] = usePersisted("lemma.pinned", false);
  const [showLyrics, setShowLyrics] = usePersisted("lemma.showLyrics", true);
  const [setupOpen, setSetupOpen] = useState(false);
  const [setupKind, setSetupKind] = useState<"vlc" | "library" | "fix" | "identify">("vlc");
  const [notice, setNotice] = useState(false);
  // A short message: the quit hotkey was pressed once (Rust quits on a second press), or the native
  // side has news (the update check result).
  const [flash, setFlash] = useState<Flash | null>(null);
  const keys = useHotkeys();
  const keysRef = useRef(keys);
  keysRef.current = keys;
  const vlcLink = useVlcLink();
  const leaveTimer = useRef<number | undefined>(undefined);
  const wheelAcc = useRef(0);
  // After a wheel turn on VLC, the new volume is shown for a moment ("VLC volume 60%").
  const volumeWheelAt = useRef(0);
  const [volumeHint, setVolumeHint] = useState<number | null>(null);
  // "Scroll to change volume": shown once the cursor rests on the expanded island, until the wheel is used.
  const [scrollHint, setScrollHint] = useState(false);
  const hintTimers = useRef<number[]>([]);
  const hintShown = useRef(false); // already shown during this hover
  const wheeled = useRef(false);
  const clearHint = () => {
    hintTimers.current.forEach((t) => window.clearTimeout(t));
    hintTimers.current = [];
  };

  const setOver = useCallback((over: boolean) => {
    window.clearTimeout(leaveTimer.current);
    if (over) setHover(true);
    else leaveTimer.current = window.setTimeout(() => setHover(false), LEAVE_DELAY_MS);
  }, []);

  // The window is click-through, so the webview can't see the cursor on its own:
  // the native side tracks it and tells us when it is over the pill.
  useEffect(() => on<boolean>("lemma://over", setOver), [setOver]);

  // Hotkeys that change UI-side state (pin, lyrics on/off). Refs so the listener sees the latest values.
  const uiState = useRef({ pinned, showLyrics });
  uiState.current = { pinned, showLyrics };
  // The arrange key: with a single island there is nothing to swap, so the native side moves it instead.
  const arrangeRef = useRef<() => void>(() => {});
  useEffect(
    () =>
      on<string>("lemma://hotkey", (action) => {
        if (action === "pin") setPinned(!uiState.current.pinned);
        else if (action === "lyrics") setShowLyrics(!uiState.current.showLyrics);
        else if (action === "arrange") arrangeRef.current();
        else if (action === "quit-armed") {
          const key = keysRef.current.quit ?? "the quit key";
          setFlash({ icon: "?", title: "Quit Lemma?", detail: `Press ${key} again within 3 s`, ms: QUIT_HINT_MS });
        }
      }),
    [setPinned, setShowLyrics],
  );
  useEffect(
    () =>
      on<{ title: string; detail: string }>("lemma://message", (m) =>
        setFlash({ icon: "i", title: m.title, detail: m.detail, ms: MESSAGE_MS }),
      ),
    [],
  );
  useEffect(() => {
    if (!flash) return;
    const t = window.setTimeout(() => setFlash(null), flash.ms);
    return () => window.clearTimeout(t);
  }, [flash]);

  // The tray's "VLC setup..." item.
  useEffect(
    () =>
      on<string | null>("lemma://setup", (kind) => {
        setSetupKind(kind === "library" ? "library" : kind === "fix" ? "fix" : kind === "identify" ? "identify" : "vlc");
        setSetupOpen(true);
      }),
    [],
  );

  // First launch: ask where the library lives (once; skipping is remembered).
  useEffect(() => {
    let stale = false;
    void call<LibraryInfo>("library_get").then((i) => {
      if (stale || !i || i.asked) return;
      setSetupKind("library");
      setSetupOpen(true);
    });
    return () => {
      stale = true;
    };
  }, []);

  // The form types text, so the overlay must be allowed to take keyboard focus while it is open.
  useEffect(() => {
    if (!setupOpen) return;
    void call("set_focusable", { on: true });
    return () => void call("set_focusable", { on: false });
  }, [setupOpen]);

  // Say so once when VLC turns out to want another password (nothing else would show it).
  useEffect(() => {
    if (vlcLink !== "password") {
      setNotice(false);
      return;
    }
    setNotice(true);
    const t = window.setTimeout(() => setNotice(false), NOTICE_MS);
    return () => window.clearTimeout(t);
  }, [vlcLink]);

  const { active } = state;
  const peekKey = `${state.app}|${state.title}|${state.artist}`;

  // The player's own cover wins; the web one fills in when it has none.
  const settings = useSettings();
  // The theme is a data attribute on <html>: styles/themes.css does the rest.
  useEffect(() => {
    document.documentElement.dataset.theme = settings.theme;
  }, [settings.theme]);
  const { art, shown: artShown } = useArt(state, settings.covers);
  const accent = useAccent(art);

  const fetched = useLyrics(state.trackKey);
  const available = settings.lyrics ? fetched : null;
  // Hidden lyrics behave as if there were none: no lyric block, no lyric line in the peek.
  const lyrics = showLyrics ? available : null;
  // Plain lyrics have no timing: they are a scrollable block and nothing follows the song.
  const synced = lyrics && !lyrics.plain ? lyrics : null;
  const plainLines = lyrics?.plain ? lyrics.lines.map((l) => l.text) : null;
  const lyricIdx = useLyricIndex(synced, state, receivedAt, settings.lyricsOffsetMs);
  const hasLyrics = lyrics !== null;
  const lines = synced?.lines ?? [];
  const curLyric = lyricIdx >= 0 ? lines[lyricIdx]?.text ?? "" : "";
  const prevLyric = lyricIdx > 0 ? lines[lyricIdx - 1]?.text ?? "" : "";
  const nextLyric = lines[lyricIdx + 1]?.text ?? "";

  // Pop open briefly on a new track or when play/pause flips.
  useEffect(() => {
    if (!active) return;
    setPeek(true);
    const t = window.setTimeout(() => setPeek(false), PEEK_MS);
    return () => window.clearTimeout(t);
  }, [active, peekKey, state.playing]);

  // Tuck away after lingering paused.
  useEffect(() => {
    if (!active || state.playing) {
      setIdle(false);
      return;
    }
    const t = window.setTimeout(() => setIdle(true), PAUSE_LINGER_MS);
    return () => window.clearTimeout(t);
  }, [active, state.playing]);

  // In click-through mode hovering only fades the island; it never opens it (you can't click it anyway).
  const hovering = hover && !settings.clickThrough;
  const clock = useClock(settings.clock);

  const mode: Mode = flash
    ? "notice"
    : setupOpen
    ? setupKind === "fix"
      ? "fix"
      : "setup"
    : notice && !(active && (hovering || pinned))
      ? "notice"
      : !active
        ? settings.clickThrough
          ? "compact"
          : "hidden"
        : hovering || pinned
          ? hasLyrics
            ? "lyrics"
            : "expanded"
          : peek
            ? "peek"
            : idle && !settings.clickThrough
              ? "hidden"
              : "compact";

  // The islands. Up next exists for VLC while the playlist order means something; the others only come
  // out beside the main one while it is open (hover or pinned). Identify also shows itself while it works,
  // even when the main island is hidden (the tray's "Identify song").
  const queueNames = upNextOf(state);
  const queueOn = settings.queueIsland && queueNames.length > 0;
  const identify = useIdentify();
  const identifyBusy = identify.phase !== "idle" || identify.auto;
  const identifyOn = settings.identifyIsland || identifyBusy;
  const grouped = mode === "expanded" || mode === "lyrics";
  // Every playing player is an island with a stable id (`p:<key>`, the key survives a change of title), and
  // they take part in the arrangement like the others: whichever player comes to the centre is switched to
  // (the main island then shows it). `mainRing` is the island of the player on show.
  const mainKeyId = `p:${state.key || "main"}`;
  const [pending, setPending] = useState<string | null>(null);
  const mainRing = pending ?? mainKeyId;
  const otherId = (o: Other) => `p:${o.key}`;
  const room = Math.max(0, 5 - 1 - (queueOn ? 1 : 0) - (identifyOn ? 1 : 0));
  // While a switch is under way the player that was on show is not in `others` yet: keep its island so the order holds.
  const leaving: Other[] =
    pending !== null && pending !== mainKeyId && state.active && state.playing
      ? [{ kind: state.app === "VLC" ? "vlc" : "system", app: state.app, title: state.title, artist: state.artist, art: state.art, key: state.key }]
      : [];
  const others = [...leaving, ...(state.others ?? [])].filter((o) => otherId(o) !== mainRing).slice(0, room);
  const allIds = [mainRing, ...(queueOn ? ["queue"] : []), ...(identifyOn ? ["identify"] : []), ...others.map(otherId)];
  const arrangement = useArrangement(allIds);
  // A player in the centre is the one that plays: ask for it when the user moved it there.
  const switchTo = (next: { order: string[] }) => {
    const id = next.order[0];
    const o = id?.startsWith("p:") && id !== mainRing ? others.find((x) => otherId(x) === id) : undefined;
    if (!o) return;
    setPending(id);
    void call("media_focus", { kind: o.kind, key: o.key });
  };
  arrangeRef.current = () => (allIds.length < 2 ? void call("arrange_single") : switchTo(arrangement.arrange()));
  useEffect(() => {
    if (pending === null) return;
    if (pending === mainKeyId) return setPending(null);
    const t = window.setTimeout(() => setPending(null), 2500);
    return () => window.clearTimeout(t);
  }, [pending, mainKeyId]);
  // When the player on show changes by itself (Windows picked another) and it was in the centre, the new one takes the centre.
  const prevMain = useRef(mainKeyId);
  useEffect(() => {
    const was = prevMain.current;
    prevMain.current = mainKeyId;
    if (was !== mainKeyId && arrangement.order[0] === was) arrangement.bring(mainKeyId);
  }, [mainKeyId]); // eslint-disable-line react-hooks/exhaustive-deps
  const isShown = (id: string) => id.startsWith("p:") ? (id === mainRing ? mode !== "hidden" : grouped) : id === "queue" ? queueOn && grouped : identifyOn && (grouped || identifyBusy);
  const identifyView_ = identifyView(identify);
  // A match takes the centre while it is on show (the others step aside as small islands).
  const resultUp = identifyView_ === "result" || identifyView_ === "question";
  const shown = arrangement.order.filter(isShown);
  const list = resultUp && shown.includes("identify") ? ["identify", ...shown.filter((id) => id !== "identify")] : shown;
  const centre = list[0] ?? mainRing;
  const mainMode: Mode = grouped && list.length > 1 && centre !== mainRing ? "mini" : mode;
  const queueBig = centre === "queue";

  const modeRef = useRef<Mode>(mode);
  modeRef.current = mainMode;
  const armHint = (e: PointerEvent<HTMLDivElement>) => {
    clearHint();
    setScrollHint(false);
    if (settings.volumeHintSeen || wheeled.current || hintShown.current) return;
    if (modeRef.current !== "expanded" && modeRef.current !== "lyrics") return;
    // Not on a button, the progress bar or scrollable plain lyrics: the wheel does something else there.
    if ((e.target as HTMLElement).closest?.("button, .progress, .plain-lyrics")) return;
    hintTimers.current.push(
      window.setTimeout(() => {
        hintShown.current = true;
        setScrollHint(true);
        hintTimers.current.push(window.setTimeout(() => setScrollHint(false), HINT_MS));
      }, HINT_REST_MS),
    );
  };
  useEffect(() => clearHint, []);

  // Where each island goes in the canvas (slot 0 of `list` is the big one in the middle).
  const boxOf = (id: string) =>
    id === mainRing ? SIZE[mainMode] : id.startsWith("p:") ? SIZE.mini : id === "queue" ? (queueBig ? QUEUE_SIZE.big : QUEUE_SIZE.mini) : IDENTIFY_SIZE[identifyView_];
  const boxes = list.map(boxOf);
  const spots = place(settings.align, boxes);
  const away = { x: (CANVAS.w - SIZE.compact.w) / 2, y: TOP, scale: 1, rotate: 0, z: 0, opacity: 1 };
  const spotOf = (id: string) => spots[list.indexOf(id)] ?? spots[0] ?? away;

  // Tell the native side where the islands are going to be: one mouse region each. A main island that
  // is only idle-hidden keeps its (invisible) spot, so hovering it still brings it back.
  const mainHot = active || mode === "setup" || mode === "fix" || mode === "notice";
  const rects = list.map((_, k) => hitOf(spots[k], boxes[k], spots[k].y <= SIZE.compact.h, settings.align === "fan" && k > 0));
  if (mainHot && mode === "hidden") rects.push(hitOf(place(settings.align, [SIZE.hidden])[0], SIZE.hidden, true));
  const rectsKey = JSON.stringify(rects);
  useEffect(() => {
    void call("set_hit_rects", { rects: JSON.parse(rectsKey) });
  }, [rectsKey]);

  // Wheel over the island (not the progress bar, which seeks) changes the system volume.
  // One mouse notch is 100 units; smooth trackpad scrolling adds up to the same.
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    if (mainMode !== "expanded" && mainMode !== "lyrics") return;
    // Over plain lyrics the wheel scrolls the text instead.
    if ((e.target as HTMLElement).closest?.(".plain-lyrics")) return;
    if (!wheeled.current) {
      wheeled.current = true;
      clearHint();
      setScrollHint(false);
      if (!settings.volumeHintSeen) void call("volume_hint_done");
    }
    wheelAcc.current += e.deltaY;
    const notches = Math.trunc(wheelAcc.current / WHEEL_NOTCH);
    if (notches === 0) return;
    wheelAcc.current -= notches * WHEEL_NOTCH;
    // Wheel up = volume up. VLC's own volume while VLC is the player, the Windows volume otherwise.
    if (isVlc) {
      volumeWheelAt.current = performance.now();
      media.volume(-notches);
    } else {
      void call("volume_step", { steps: -notches });
    }
  };

  // Ask the native side for live audio levels only while they can be seen.
  const wantViz = settings.visualizer && state.playing && mainMode !== "hidden" && mainMode !== "setup" && mainMode !== "fix" && mainMode !== "notice" && mainMode !== "mini";
  useEffect(() => {
    void call("set_viz", { on: wantViz });
    return () => void call("set_viz", { on: false });
  }, [wantViz]);

  const hidden = mainMode === "hidden";

  const openSetup = (kind: "vlc" | "identify" = "vlc") => {
    setSetupKind(kind);
    setSetupOpen(true);
  };
  // Click-through: the small island stays on as a quiet ornament (lemon, time, bars that rest when nothing plays).
  const ornament = settings.clickThrough;
  const status = ornament ? <Equalizer playing={active && state.playing} /> : state.playing ? <Equalizer playing /> : <PauseGlyph />;
  const controls = { toggle, next, prev, seek };
  // The player's own volume exists for VLC only.
  const isVlc = state.app === "VLC";
  useEffect(() => {
    if (!isVlc || performance.now() - volumeWheelAt.current > 1500) return;
    setVolumeHint(state.volume);
    const t = window.setTimeout(() => setVolumeHint(null), 1200);
    return () => window.clearTimeout(t);
  }, [state.volume, isVlc]);
  const toggles = {
    pinned,
    onPin: () => setPinned(!pinned),
    // Only offered when this track has lyrics.
    lyricsOn: available ? showLyrics : null,
    onLyrics: () => setShowLyrics(!showLyrics),
  };

  // One island's look: its spot, and the pass-through while a swap is under way (the one coming to the
  // centre is in front and a little bigger, the one leaving goes behind and dims).
  const lookOf = (id: string, box: { w: number; h: number; r: number }, hiddenAway = false) => {
    const p = spotOf(id);
    const role = arrangement.swap?.in === id ? "in" : arrangement.swap?.out === id ? "out" : null;
    const first = arrangement.swap?.phase === 1;
    // An island that is not out tucks behind the one in the centre.
    const home = spots[0] ?? away;
    const homeW = boxes[0]?.w ?? SIZE.compact.w;
    return {
      animate: {
        x: hiddenAway ? home.x + (homeW - box.w) / 2 : p.x,
        y: hiddenAway ? home.y : p.y,
        width: box.w,
        height: box.h,
        borderRadius: box.r,
        scale: hiddenAway ? 0.9 : role && first ? (role === "in" ? 1.06 : 0.94) : p.scale,
        rotate: hiddenAway ? 0 : p.rotate,
        opacity: hiddenAway ? 0 : (role === "out" && first ? 0.7 : p.opacity) * (settings.clickThrough && hover ? 0.5 : 1),
      },
      zIndex: hiddenAway ? 0 : role && first ? (role === "in" ? 40 : 5) : p.z,
      transition: { default: { ...SPRING, delay: role === "out" ? 0.04 : 0 }, opacity: { duration: 0.2 } },
    };
  };
  const mainLook = lookOf(mainRing, SIZE[mainMode]);
  const queueLook = lookOf("queue", queueBig ? QUEUE_SIZE.big : QUEUE_SIZE.mini, !list.includes("queue"));
  const identifyLook = lookOf("identify", IDENTIFY_SIZE[identifyView_], !list.includes("identify"));
  if (hidden) mainLook.animate.y -= 8;
  if (hidden) mainLook.animate.opacity = 0;

  return (
    <div
      className="stage"
      style={accent ? ({ "--accent": accent.accent, "--accent-base": accent.base } as CSSProperties) : undefined}
      onContextMenu={(e) => e.preventDefault()}
    >
      {queueOn && (
        <motion.div
          className={queueBig ? "pill" : "pill small"}
          initial={false}
          animate={queueLook.animate}
          style={{ zIndex: queueLook.zIndex, pointerEvents: list.includes("queue") ? "auto" : "none" }}
          transition={queueLook.transition}
          onPointerEnter={() => setOver(true)}
          onPointerLeave={() => setOver(false)}
          onClick={queueBig ? undefined : () => arrangement.bring("queue")}
        >
          <Layer show={queueBig} w={QUEUE_SIZE.big.w} h={QUEUE_SIZE.big.h}>
            <QueueBig names={queueNames} />
          </Layer>
          <Layer show={!queueBig} w={QUEUE_SIZE.mini.w} h={QUEUE_SIZE.mini.h}>
            <QueueMini names={queueNames} />
          </Layer>
        </motion.div>
      )}
      {others.map((o) => {
        const id = otherId(o);
        const look = lookOf(id, SIZE.mini, !list.includes(id));
        return (
          <motion.div
            key={id}
            className="pill small"
            initial={false}
            animate={look.animate}
            style={{ zIndex: look.zIndex, pointerEvents: list.includes(id) ? "auto" : "none" }}
            transition={look.transition}
            onPointerEnter={() => setOver(true)}
            onPointerLeave={() => setOver(false)}
            onClick={() => switchTo(arrangement.bring(id))}
            title={`${o.title}${o.artist ? " - " + o.artist : ""}: click to show this player`}
          >
            <Layer show w={SIZE.mini.w} h={SIZE.mini.h}>
              <div className="row mini">
                <Art src={isWebPlayer(o.app) ? LEMON : o.art} size={40} radius={12} />
                <div className="meta">
                  <div className="title">{o.title}</div>
                  <div className="artist">{o.artist || appLabel(o.app)}</div>
                </div>
              </div>
            </Layer>
          </motion.div>
        );
      })}
      {identifyOn && (
        <motion.div
          className="pill"
          initial={false}
          animate={identifyLook.animate}
          style={{ zIndex: identifyLook.zIndex, pointerEvents: list.includes("identify") ? "auto" : "none" }}
          transition={identifyLook.transition}
          onPointerEnter={() => setOver(true)}
          onPointerLeave={() => setOver(false)}
        >
          <Layer show={identifyView_ === "dot"} w={IDENTIFY_SIZE.dot.w} h={IDENTIFY_SIZE.dot.h}>
            <IdentifyDot state={identify} />
          </Layer>
          <Layer show={identifyView_ === "text"} w={IDENTIFY_SIZE.text.w} h={IDENTIFY_SIZE.text.h}>
            <IdentifyText state={identify} onSetup={() => openSetup("identify")} />
          </Layer>
          <Layer show={identifyView_ === "result"} w={IDENTIFY_SIZE.result.w} h={IDENTIFY_SIZE.result.h}>
            {identifyView_ === "result" && <IdentifyResult state={identify} />}
          </Layer>
          <Layer show={identifyView_ === "question"} w={IDENTIFY_SIZE.question.w} h={IDENTIFY_SIZE.question.h}>
            {identifyView_ === "question" && <IdentifyResult state={identify} />}
          </Layer>
        </motion.div>
      )}
      <motion.div
        className={mainMode === "mini" ? "pill small" : "pill"}
        initial={false}
        animate={mainLook.animate}
        style={{ zIndex: mainLook.zIndex }}
        transition={mainLook.transition}
        onClick={mainMode === "mini" ? () => arrangement.bring(mainRing) : undefined}
        onPointerEnter={() => setOver(true)}
        onPointerMove={armHint}
        onPointerLeave={() => {
          setOver(false);
          clearHint();
          setScrollHint(false);
          hintShown.current = false;
        }}
        onWheel={onWheel}
      >
        {volumeHint === null && scrollHint && (
          <div className="vol-hint" role="status">
            Scroll to change volume
          </div>
        )}
        {volumeHint !== null && (
          <div className="vol-hint" role="status">
            VLC volume {volumeHint}%
          </div>
        )}
        <Layer show={mainMode === "mini"} w={SIZE.mini.w} h={SIZE.mini.h}>
          <div className="row mini">
            <Art src={artShown} size={40} radius={12} />
            <div className="meta">
              <div className="title">{state.title || "Unknown title"}</div>
              <div className="artist">{state.artist || appLabel(state.app)}</div>
            </div>
          </div>
        </Layer>

        <Layer show={mainMode === "compact"} w={SIZE.compact.w} h={SIZE.compact.h}>
          <div className="row compact">
            <Art src={ornament ? LEMON : artShown} size={24} radius={8} />
            {settings.clock && <span className="clock">{clock}</span>}
            {status}
          </div>
        </Layer>

        <Layer show={mainMode === "peek"} w={SIZE.peek.w} h={SIZE.peek.h}>
          <div className="row peek">
            <Art src={artShown} size={46} radius={14} />
            <div className="meta">
              <div className="title">{state.title || "Unknown title"}</div>
              {curLyric ? (
                <div className="artist lyric">{curLyric}</div>
              ) : (
                <div className="artist">{state.artist || appLabel(state.app)}</div>
              )}
            </div>
            {status}
          </div>
        </Layer>

        <Layer show={mainMode === "expanded"} w={SIZE.expanded.w} h={SIZE.expanded.h}>
          <Expanded media={media} controls={controls} running={mainMode === "expanded"} art={artShown} toggles={toggles} vlcLink={vlcLink} onSetup={openSetup} showUpNext={settings.upNext} />
        </Layer>

        <Layer show={mainMode === "lyrics"} w={SIZE.lyrics.w} h={SIZE.lyrics.h}>
          <Expanded
            media={media}
            controls={controls}
            running={mainMode === "lyrics"}
            art={artShown}
            toggles={toggles}
            vlcLink={vlcLink}
            onSetup={openSetup}
            showUpNext={settings.upNext}
            lyrics={
              plainLines ? (
                <PlainLyrics key={state.trackKey} lines={plainLines} />
              ) : (
                <LyricsBlock idx={lyricIdx} prev={prevLyric} cur={curLyric} next={nextLyric} />
              )
            }
          />
        </Layer>

        <Layer show={mainMode === "notice"} w={SIZE.notice.w} h={SIZE.notice.h}>
          {flash ? (
            <div className="row peek notice flash-row">
              <div className="notice-icon" aria-hidden>
                {flash.icon}
              </div>
              <div className="meta">
                <div className="title">{flash.title}</div>
                <div className="artist">{flash.detail}</div>
              </div>
            </div>
          ) : (
            <button type="button" className="row peek notice" onClick={() => openSetup()}>
              <div className="notice-icon" aria-hidden>
                !
              </div>
              <div className="meta">
                <div className="title">VLC needs its password</div>
                <div className="artist">Click to set it up</div>
              </div>
            </button>
          )}
        </Layer>

        <Layer show={mainMode === "setup"} w={SIZE.setup.w} h={SIZE.setup.h}>
          {setupOpen && setupKind === "library" ? <LibrarySetup onClose={() => setSetupOpen(false)} /> : null}
          {setupOpen && setupKind === "vlc" ? <VlcSetup link={vlcLink} onClose={() => setSetupOpen(false)} /> : null}
          {setupOpen && setupKind === "identify" ? <IdentifySetup onClose={() => setSetupOpen(false)} /> : null}
        </Layer>

        <Layer show={mainMode === "fix"} w={SIZE.fix.w} h={SIZE.fix.h}>
          {setupOpen && setupKind === "fix" ? (
            <FixSong
              onClose={() => setSetupOpen(false)}
              onDone={(title, detail) => setFlash({ icon: "i", title, detail, ms: MESSAGE_MS })}
            />
          ) : null}
        </Layer>
      </motion.div>
    </div>
  );
}

interface ExpandedProps {
  media: MediaApi;
  controls: Pick<MediaApi, "toggle" | "next" | "prev" | "seek">;
  running: boolean;
  /** Cover to show: the player's own, else the one fetched from the web. */
  art: string | null;
  toggles: Toggles;
  /** VLC's web interface wants another password: the player chip becomes a link to the setup form. */
  vlcLink: VlcLink;
  onSetup: () => void;
  /** The "Up next" setting (tray). */
  showUpNext: boolean;
  /** Lyric lines, shown between the track info and the progress bar. */
  lyrics?: ReactNode;
}

function Expanded({ media, controls, running, art, toggles, vlcLink, onSetup, showUpNext, lyrics }: ExpandedProps) {
  const { receivedAt } = media;
  const state = showUpNext ? media.state : { ...media.state, upNext: [] };
  // Shuffle and repeat exist for VLC only.
  const vlcModes =
    state.app === "VLC"
      ? { shuffle: state.shuffle, repeat: state.repeat, onShuffle: media.shuffle, onRepeat: media.repeat }
      : undefined;
  return (
    <div className="exp">
      <div className="exp-top">
        <Art src={art} size={64} radius={14} />
        <div className="meta">
          <div className="title big">{state.title || "Unknown title"}</div>
          <div className="artist">{state.artist || state.album || "Unknown artist"}</div>
          {vlcLink === "password" ? (
            <button type="button" className="app switch warn" onClick={onSetup} title="VLC is running but rejected the password: click to set it">
              {appLabel(state.app)} · VLC password?
            </button>
          ) : state.sources > 1 ? (
            <button
              type="button"
              className="app switch"
              onClick={media.switchSource}
              title="Two players are available: click to show the other one"
            >
              {appLabel(state.app)}
              <svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
                <path d="M7 4 3 8l4 4M3 8h14M17 20l4-4-4-4M21 16H7" />
              </svg>
            </button>
          ) : (
            <div className="app">{appLabel(state.app)}</div>
          )}
        </div>
        <div className="exp-side">
          <div className="exp-actions">
            <FullLyricsButton />
            <QuitButton />
          </div>
          <Equalizer playing={state.playing} />
        </div>
      </div>
      {lyrics}
      <Progress state={state} receivedAt={receivedAt} running={running} onSeek={controls.seek} onNext={controls.next} />
      <Controls
        playing={state.playing}
        onPrev={controls.prev}
        onToggle={controls.toggle}
        onNext={controls.next}
        toggles={toggles}
        vlc={vlcModes}
        upNext={upNextOf(state)}
      />
    </div>
  );
}

/**
 * One view of the pill. Every view has a fixed size and is centred inside the
 * (clipped) pill, so the pill's resize reveals content instead of reflowing it.
 */
function Layer({ show, w, h, children }: { show: boolean; w: number; h: number; children: ReactNode }) {
  return (
    <motion.div
      className="layer"
      style={{ width: w, height: h, pointerEvents: show ? "auto" : "none" }}
      initial={false}
      animate={{ opacity: show ? 1 : 0, scale: show ? 1 : 0.96 }}
      transition={{ duration: show ? 0.2 : 0.1, delay: show ? 0.08 : 0 }}
      aria-hidden={!show}
    >
      {children}
    </motion.div>
  );
}
