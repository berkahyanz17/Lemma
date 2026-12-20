import type { ReactNode } from "react";
import { appLabel, Art, Controls, upNextOf, type Toggles, Equalizer, Progress, QuitButton, FullLyricsButton } from "./parts";
import type { MediaApi } from "../hooks/useMedia";
import type { VlcLink } from "../lib/types";

export interface ExpandedProps {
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

export function Expanded({ media, controls, running, art, toggles, vlcLink, onSetup, showUpNext, lyrics }: ExpandedProps) {
  const { receivedAt } = media;
  const state = showUpNext ? media.state : { ...media.state, upNext: [] };
  // Shuffle and repeat: VLC always, other players only when their session says they can.
  const vlcModes =
    state.canShuffle || state.canRepeat
      ? {
          shuffle: state.shuffle,
          repeat: state.repeat,
          onShuffle: state.canShuffle ? media.shuffle : undefined,
          onRepeat: state.canRepeat ? media.repeat : undefined,
        }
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
