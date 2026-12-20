//! Commands for the "Fix this song" form (tray > Lyrics and covers): search LRCLIB, save the song
//! the user picked for the track on screen, or forget the pick. The pick itself is stored by
//! `library::picks`; the lyrics and cover workers read it on their next lookup.

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::State;

use crate::library::picks::{self, Pick};
use crate::lyrics::lrc::{self, Candidate};
use crate::media::model::RETRY_EPOCH;
use crate::media::MediaHandle;
use crate::shell::settings::Settings;

/// The track on screen and the song picked for it before, if any.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixInfo {
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub picked: Option<Pick>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchReply {
    pub items: Vec<Candidate>,
    pub error: Option<String>,
}

fn picks_path(settings: &Settings) -> Option<std::path::PathBuf> {
    let root = settings.get().library_root;
    picks::path(root.as_deref(), crate::shell::paths::app_dir().as_deref())
}

#[tauri::command]
pub fn fix_info(media: State<'_, MediaHandle>, settings: State<'_, Settings>) -> FixInfo {
    let Some((title, artist, file)) = media.track() else {
        return FixInfo {
            playing: false,
            title: String::new(),
            artist: String::new(),
            picked: None,
        };
    };
    let picked = picks_path(&settings)
        .and_then(|p| picks::get(&p, &picks::key_for(file.as_deref(), &title, &artist)));
    FixInfo {
        playing: true,
        title,
        artist,
        picked,
    }
}

/// Look text up on LRCLIB (off the UI thread: it is a network call).
#[tauri::command]
pub async fn fix_search(query: String) -> SearchReply {
    let found =
        tauri::async_runtime::spawn_blocking(move || lrc::search_candidates(lrc::API, &query))
            .await;
    match found {
        Ok(Ok(items)) => SearchReply { items, error: None },
        Ok(Err(_)) | Err(_) => SearchReply {
            items: Vec::new(),
            error: Some(
                "Couldn't reach the lyrics service. Check the connection and try again.".into(),
            ),
        },
    }
}

/// Save `pick` as the song for the track on screen, or with `None` go back to automatic matching.
/// Returns the reason when it didn't work. Both workers then look the track up again.
#[tauri::command]
pub fn fix_pick(
    media: State<'_, MediaHandle>,
    settings: State<'_, Settings>,
    pick: Option<Pick>,
) -> Option<String> {
    let Some((title, artist, file)) = media.track() else {
        return Some("Nothing is playing.".into());
    };
    if pick
        .as_ref()
        .is_some_and(|p| p.title.trim().is_empty() || p.artist.trim().is_empty())
    {
        return Some("Pick a song from the list first.".into());
    }
    let Some(path) = picks_path(&settings) else {
        return Some("There is no place to save it.".into());
    };
    if let Err(e) = picks::set(
        &path,
        &picks::key_for(file.as_deref(), &title, &artist),
        pick.as_ref(),
    ) {
        return Some(e);
    }
    // The media thread asks about the track on screen again, and the workers forget their misses.
    RETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
    None
}
