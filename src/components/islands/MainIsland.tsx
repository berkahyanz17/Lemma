import { motion } from "motion/react";
import { appLabel, Art, Equalizer, LyricsBlock, PauseGlyph, PlainLyrics, type Toggles } from "../parts";
import { Layer } from "../Layer";
import { Expanded } from "../Expanded";
import { FixSong } from "../FixSong";
import { IdentifySetup } from "../IdentifySetup";
import { LibrarySetup } from "../LibrarySetup";
import { VlcSetup } from "../VlcSetup";
import { setupSize, SIZE, type Mode } from "../../lib/layout";
import { LEMON } from "../../lib/web";
import { sleepLabel } from "../../hooks/useSleep";
import type { Flash } from "../../hooks/useFlash";
import { MESSAGE_MS } from "../../hooks/useFlash";
import type { MediaApi } from "../../hooks/useMedia";
import type { useVolumeUi } from "../../hooks/useVolumeUi";
import type { SetupKind } from "../../lib/mode";
import type { Settings, VlcLink } from "../../lib/types";
import type { Look } from "./look";

/** Lyric lines for the lyrics view: plain (scrolling text) or synced (previous, current, next). */
export interface LyricView {
  plainLines: string[] | null;
  idx: number;
  prev: string;
  cur: string;
  next: string;
}

export interface MainIslandProps {
  look: Look;
  mode: Mode;
  media: MediaApi;
  /** The cover to draw (the player's own, the web one, or the lemon). */
  art: string | null;
  settings: Settings;
  clock: string;
  /** Seconds left on the sleep timer (null = off). */
  sleepLeft: number | null;
  lyric: LyricView;
  flash: Flash | null;
  setFlash: (f: Flash) => void;
  setup: { open: boolean; kind: SetupKind; close: () => void; openSetup: (k?: SetupKind) => void };
  vlcLink: VlcLink;
  toggles: Toggles;
  volume: ReturnType<typeof useVolumeUi>;
  setOver: (over: boolean) => void;
  /** Clicking the island while it is a small one brings it to the centre. */
  onBring: () => void;
}

/** The main island: the player on show, in all its views (small, peek, open, lyrics, message, forms). */
export function MainIsland({ look, mode, media, art, settings, clock, sleepLeft, lyric, flash, setFlash, setup, vlcLink, toggles, volume, setOver, onBring }: MainIslandProps) {
  const { state, toggle, next, prev, seek } = media;
  const controls = { toggle, next, prev, seek };
  // Click-through: the small island stays on as a quiet ornament (cover or lemon, time, bars that rest when nothing plays).
  const ornament = settings.clickThrough;
  const status = ornament ? <Equalizer playing={state.active && state.playing} /> : state.playing ? <Equalizer playing /> : <PauseGlyph />;
  const openSetup = () => setup.openSetup();
  return (
    <motion.div
      className={mode === "mini" ? "pill small" : "pill"}
      initial={false}
      animate={look.animate}
      style={{ zIndex: look.zIndex }}
      transition={look.transition}
      onClick={mode === "mini" ? onBring : undefined}
      onPointerEnter={() => setOver(true)}
      onPointerMove={volume.onPointerMove}
      onPointerLeave={() => {
        setOver(false);
        volume.onPointerLeave();
      }}
      onWheel={volume.onWheel}
    >
      {volume.volumeHint === null && volume.scrollHint && (
        <div className="vol-hint" role="status">
          Scroll to change volume
        </div>
      )}
      {volume.volumeHint !== null && (
        <div className="vol-hint" role="status">
          VLC volume {volume.volumeHint}%
        </div>
      )}
      <Layer show={mode === "mini"} w={SIZE.mini.w} h={SIZE.mini.h}>
        <div className="row mini">
          <Art src={art} size={40} radius={12} />
          <div className="meta">
            <div className="title">{state.title || "Unknown title"}</div>
            <div className="artist">{state.artist || appLabel(state.app)}</div>
          </div>
        </div>
      </Layer>

      <Layer show={mode === "compact"} w={SIZE.compact.w} h={SIZE.compact.h}>
        <div className="row compact">
          <Art src={ornament ? (state.active && art) || LEMON : art} size={24} radius={8} />
          {(settings.clock || sleepLeft !== null) && (
            <span className="clock">
              {settings.clock && clock}
              {sleepLeft !== null && <span className="zchip">z {sleepLabel(sleepLeft)}</span>}
            </span>
          )}
          {status}
        </div>
      </Layer>

      <Layer show={mode === "peek"} w={SIZE.peek.w} h={SIZE.peek.h}>
        <div className="row peek">
          <Art src={art} size={46} radius={14} />
          <div className="meta">
            <div className="title">{state.title || "Unknown title"}</div>
            {lyric.cur ? (
              <div className="artist lyric">{lyric.cur}</div>
            ) : (
              <div className="artist">{state.artist || appLabel(state.app)}</div>
            )}
          </div>
          {status}
        </div>
      </Layer>

      <Layer show={mode === "expanded"} w={SIZE.expanded.w} h={SIZE.expanded.h}>
        <Expanded media={media} controls={controls} running={mode === "expanded"} art={art} toggles={toggles} vlcLink={vlcLink} onSetup={openSetup} showUpNext={settings.upNext} />
      </Layer>

      <Layer show={mode === "lyrics"} w={SIZE.lyrics.w} h={SIZE.lyrics.h}>
        <Expanded
          media={media}
          controls={controls}
          running={mode === "lyrics"}
          art={art}
          toggles={toggles}
          vlcLink={vlcLink}
          onSetup={openSetup}
          showUpNext={settings.upNext}
          lyrics={
            lyric.plainLines ? (
              <PlainLyrics key={state.trackKey} lines={lyric.plainLines} />
            ) : (
              <LyricsBlock idx={lyric.idx} prev={lyric.prev} cur={lyric.cur} next={lyric.next} />
            )
          }
        />
      </Layer>

      <Layer show={mode === "notice"} w={SIZE.notice.w} h={SIZE.notice.h}>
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
          <button type="button" className="row peek notice" onClick={openSetup}>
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

      <Layer show={mode === "setup"} w={SIZE.setup.w} h={setupSize(setup.kind).h}>
        {setup.open && setup.kind === "library" ? <LibrarySetup onClose={setup.close} /> : null}
        {setup.open && setup.kind === "vlc" ? <VlcSetup link={vlcLink} onClose={setup.close} /> : null}
        {setup.open && setup.kind === "identify" ? <IdentifySetup onClose={setup.close} /> : null}
      </Layer>

      <Layer show={mode === "fix"} w={SIZE.fix.w} h={SIZE.fix.h}>
        {setup.open && setup.kind === "fix" ? (
          <FixSong onClose={setup.close} onDone={(title, detail) => setFlash({ icon: "i", title, detail, ms: MESSAGE_MS })} />
        ) : null}
      </Layer>
    </motion.div>
  );
}
