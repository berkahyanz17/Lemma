import { useEffect, useRef, useState, type CSSProperties } from "react";
import { call, on } from "../lib/bridge";
import { hitOf, place } from "../lib/arrange";
import { CANVAS, LOOK_SIZE, IDENTIFY_SIZE, SIZE, TOP, type Mode, setupSize } from "../lib/layout";
import { GAME_SIZE, type GameId } from "../lib/games";
import { pickMode } from "../lib/mode";
import { rateOf } from "../lib/rate";
import { usePersisted } from "../hooks/usePersisted";
import { useClock } from "../hooks/useClock";
import { useSleep } from "../hooks/useSleep";
import { useAccent } from "../hooks/useAccent";
import { useArt } from "../hooks/useArt";
import { useLyricIndex, useLyrics } from "../hooks/useLyrics";
import { useArrangement } from "../hooks/useArrangement";
import { useHotkeys } from "../hooks/useHotkeys";
import { useIdentify } from "../hooks/useIdentify";
import { useSettings } from "../hooks/useSettings";
import { useVlcLink } from "../hooks/useVlcLink";
import { useHover } from "../hooks/useHover";
import { useFlash } from "../hooks/useFlash";
import { useSetupPanel } from "../hooks/useSetupPanel";
import { useVolumeUi } from "../hooks/useVolumeUi";
import { identifyView } from "./IdentifyPill";
import { IdentifyIsland } from "./islands/IdentifyIsland";
import { MainIsland } from "./islands/MainIsland";
import { OtherIsland } from "./islands/OtherIsland";
import { LookIsland } from "./islands/LookIsland";
import type { Look } from "./islands/look";
import { useMedia } from "../hooks/useMedia";
import type { Other } from "../lib/types";

const SPRING = { type: "spring", stiffness: 420, damping: 34, mass: 0.8 } as const;
/** How long the pill pops open on a new track or play/pause change. */
const PEEK_MS = 3400;
/** A paused pill stays visible this long, then tucks away. */
const PAUSE_LINGER_MS = 6000;
/** How long the "VLC wants a password" hint stays up when it first appears. */
const NOTICE_MS = 7000;
/** How long the "press again to quit" hint stays; keep in sync with QUIT_CONFIRM in shell/overlay.rs. */
const QUIT_HINT_MS = 3000;

/**
 * The state machine of the overlay: it decides which islands exist, which view the main one shows, and where
 * every island goes in the canvas. The islands themselves are in `islands/`.
 */
export default function Lemma() {
  const media = useMedia();
  const { state, receivedAt } = media;
  const { hover, setOver } = useHover();
  const [peek, setPeek] = useState(false);
  const [idle, setIdle] = useState(false);
  // Both are remembered between runs.
  const [pinned, setPinned] = usePersisted("lemma.pinned", false);
  const [showLyrics, setShowLyrics] = usePersisted("lemma.showLyrics", true);
  const setup = useSetupPanel();
  const [notice, setNotice] = useState(false);
  // A short message: the quit hotkey was pressed once (Rust quits on a second press), or the native
  // side has news (the update check result).
  const { flash, setFlash } = useFlash();
  const keys = useHotkeys();
  const keysRef = useRef(keys);
  keysRef.current = keys;
  const vlcLink = useVlcLink();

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
    [setPinned, setShowLyrics, setFlash],
  );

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
  const fetched = useLyrics(state.trackKey);
  const available = settings.lyrics ? fetched : null;
  const { art, shown: artShown } = useArt(state, settings.covers, available, settings.coverMode);
  const accent = useAccent(art);
  // Hidden lyrics behave as if there were none: no lyric block, no lyric line in the peek.
  const lyrics = showLyrics ? available : null;
  // Plain lyrics have no timing: they are a scrollable block and nothing follows the song.
  const synced = lyrics && !lyrics.plain ? lyrics : null;
  const plainLines = lyrics?.plain ? lyrics.lines.map((l) => l.text) : null;
  const lyricIdx = useLyricIndex(synced, state, receivedAt, settings.lyricsOffsetMs);
  const hasLyrics = lyrics !== null;
  // The Tools island shows the current line even when the island's own lyrics are hidden, to tune the timing.
  const timed = available && !available.plain ? available : null;
  const toolIdx = useLyricIndex(timed, state, receivedAt, settings.lyricsOffsetMs);
  const toolLine = timed ? (toolIdx >= 0 ? timed.lines[toolIdx]?.text ?? "" : "") : null;
  const lines = synced?.lines ?? [];
  const lyric = {
    plainLines,
    idx: lyricIdx,
    cur: lyricIdx >= 0 ? lines[lyricIdx]?.text ?? "" : "",
    prev: lyricIdx > 0 ? lines[lyricIdx - 1]?.text ?? "" : "",
    next: lines[lyricIdx + 1]?.text ?? "",
  };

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
  // Linux Wayland: the native side says when to fade in click-through mode. Once it has spoken, the page's
  // own hover is ignored: emptying the input area leaves the page thinking the pointer never left.
  const [dimmed, setDimmed] = useState<boolean | null>(null);
  useEffect(() => on<boolean>("lemma://dim", setDimmed), []);
  const clock = useClock(settings.clock);
  const sleepLeft = useSleep();

  const mode = pickMode({
    flash: flash !== null,
    setupOpen: setup.open,
    setupKind: setup.kind,
    notice,
    active,
    hovering,
    pinned,
    peek,
    idle,
    hasLyrics,
    clickThrough: settings.clickThrough,
  });

  // The islands. Games and the players only come out beside the main one while it is open (hover or
  // pinned). Identify also shows itself while it works, even when the main island is hidden (the tray's
  // "Identify song").
  const lookOn = settings.queueIsland;
  // The game that is on (the games island grows to its size), if any.
  const [game, setGame] = useState<GameId | null>(null);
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
  const room = Math.max(0, 5 - 1 - (lookOn ? 1 : 0) - (identifyOn ? 1 : 0));
  // While a switch is under way the player that was on show is not in `others` yet: keep its island so the order holds.
  const leaving: Other[] =
    pending !== null && pending !== mainKeyId && state.active && state.playing
      ? [{ kind: state.app === "VLC" ? "vlc" : "system", app: state.app, title: state.title, artist: state.artist, art: state.art, key: state.key }]
      : [];
  const others = [...leaving, ...(state.others ?? [])].filter((o) => otherId(o) !== mainRing).slice(0, room);
  const allIds = [mainRing, ...(lookOn ? ["look"] : []), ...(identifyOn ? ["identify"] : []), ...others.map(otherId)];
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
  const isShown = (id: string) => id.startsWith("p:") ? (id === mainRing ? mode !== "hidden" : grouped) : id === "look" ? lookOn && grouped : identifyOn && (grouped || identifyBusy);
  const identifyIdle = identifyView(identify);
  // A match takes the centre while it is on show (the others step aside as small islands).
  const resultUp = identifyIdle === "result" || identifyIdle === "question";
  const shown = arrangement.order.filter(isShown);
  const list = resultUp && shown.includes("identify") ? ["identify", ...shown.filter((id) => id !== "identify")] : shown;
  const centre = list[0] ?? mainRing;
  const mainMode: Mode = grouped && list.length > 1 && centre !== mainRing ? "mini" : mode;
  const mainSize = mainMode === "setup" ? setupSize(setup.kind) : SIZE[mainMode];
  const lookBig = centre === "look";
  // The Tools island is big only while it has the centre (and the main island is open); else it is a small button.
  const identifyView_ = identifyIdle === "tools" && !(centre === "identify" && grouped) ? "mini" : identifyIdle;

  const volume = useVolumeUi(media, mainMode, settings.volumeHintSeen);

  // Where each island goes in the canvas (slot 0 of `list` is the big one in the middle).
  const boxOf = (id: string) =>
    id === mainRing ? mainSize : id.startsWith("p:") ? SIZE.mini : id === "look" ? (lookBig ? (game ? GAME_SIZE[game] : LOOK_SIZE.big) : LOOK_SIZE.mini) : IDENTIFY_SIZE[identifyView_];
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

  // Ask the native side for live audio levels only while they can be seen.
  const wantViz = settings.visualizer && state.playing && mainMode !== "hidden" && mainMode !== "setup" && mainMode !== "fix" && mainMode !== "notice" && mainMode !== "mini";
  useEffect(() => {
    void call("set_viz", { on: wantViz });
    return () => void call("set_viz", { on: false });
  }, [wantViz]);

  const toggles = {
    pinned,
    onPin: () => setPinned(!pinned),
    // Only offered when this track has lyrics.
    lyricsOn: available ? showLyrics : null,
    onLyrics: () => setShowLyrics(!showLyrics),
  };

  // One island's look: its spot, and the pass-through while a swap is under way (the one coming to the
  // centre is in front and a little bigger, the one leaving goes behind and dims).
  const lookOf = (id: string, box: { w: number; h: number; r: number }, hiddenAway = false): Look => {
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
        opacity: hiddenAway ? 0 : (role === "out" && first ? 0.7 : p.opacity) * (settings.clickThrough && (dimmed ?? hover) ? 0.5 : 1),
      },
      zIndex: hiddenAway ? 0 : role && first ? (role === "in" ? 40 : 5) : p.z,
      transition: { default: { ...SPRING, delay: role === "out" ? 0.04 : 0 }, opacity: { duration: 0.2 } },
    };
  };
  const mainLook = lookOf(mainRing, mainSize);
  const lookLook = lookOf("look", boxOf("look"), !list.includes("look"));
  const identifyLook = lookOf("identify", IDENTIFY_SIZE[identifyView_], !list.includes("identify"));
  if (mainMode === "hidden") mainLook.animate.y -= 8;
  if (mainMode === "hidden") mainLook.animate.opacity = 0;

  return (
    <div
      className="stage"
      style={accent ? ({ "--accent": accent.accent, "--accent-base": accent.base } as CSSProperties) : undefined}
      onContextMenu={(e) => e.preventDefault()}
    >
      {lookOn && (
        <LookIsland
          big={lookBig}
          game={game}
          songKey={`${state.title}|${state.artist}`}
          settings={settings}
          look={lookLook}
          shown={list.includes("look")}
          setOver={setOver}
          onBring={() => arrangement.bring("look")}
          onPlay={(id) => {
            setGame(id);
            arrangement.bring("look");
          }}
          onClose={() => setGame(null)}
        />
      )}
      {others.map((o) => {
        const id = otherId(o);
        return <OtherIsland key={id} o={o} look={lookOf(id, SIZE.mini, !list.includes(id))} shown={list.includes(id)} setOver={setOver} onPick={() => switchTo(arrangement.bring(id))} />;
      })}
      {identifyOn && (
        <IdentifyIsland onBring={() => arrangement.bring("identify")} state={identify} view={identifyView_} look={identifyLook} shown={list.includes("identify")} setOver={setOver} onSetup={() => setup.openSetup("identify")} tools={{ sleepLeft, vlc: state.app === "VLC", autoSave: settings.downloads, lyricsOn: settings.lyrics, coversOn: settings.covers, coverMode: settings.coverMode, rate: rateOf(state), canRate: state.canRate === true, openSetup: setup.openSetup, lyricLine: toolLine, offsetMs: settings.lyricsOffsetMs, volumeStep: volume.step, volumeHint: volume.volumeHint }} />
      )}
      <MainIsland
        look={mainLook}
        mode={mainMode}
        media={media}
        art={artShown}
        settings={settings}
        clock={clock}
        sleepLeft={sleepLeft}
        lyric={lyric}
        flash={flash}
        setFlash={setFlash}
        setup={setup}
        vlcLink={vlcLink}
        toggles={toggles}
        volume={volume}
        setOver={setOver}
        onBring={() => arrangement.bring(mainRing)}
      />
    </div>
  );
}
