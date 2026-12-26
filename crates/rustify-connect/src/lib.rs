//! Spotify Connect receiver shared with the native iOS client.
//!
//! The wire protocol stays in the desktop receiver source; this crate supplies
//! the small catalog adapter that its command resolver needs on iOS.

use rustify_core::catalog::{self, AlbumPage, ArtistPage, PlaylistPage, Track, COLLECTION_TRACKS_URI, load_tracks};
use rustify_core::podcast::{self, Episode, ShowPage};
use rustify_core::{ApiClient, AuthSession, Pathfinder, SpClient, SpotifyError};
use rustify_core::user_data;
use rustify_player::{Player, PlayerCommand, PlayerState, RepeatMode};
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const LIKED: &str = COLLECTION_TRACKS_URI;

fn tr(value: &str) -> &str { value }

#[derive(Clone)]
struct Route(String);

impl Route {
    fn item(uri: &str) -> Self { Self(uri.to_owned()) }
}

enum Page {
    List(PlaylistPage),
    Album(AlbumPage),
    Artist(ArtistPage),
    Show(ShowPage, Vec<Track>),
    Episode(Episode),
    Track(Track),
}

impl Page {
    fn playback(&self) -> Option<(&str, &str, &[Track])> {
        Some(match self {
            Self::List(page) => (&page.title, &page.uri, &page.tracks),
            Self::Album(page) => (&page.title, &page.uri, &page.tracks),
            Self::Artist(page) => (&page.name, &page.uri, &page.top_tracks),
            Self::Show(page, tracks) => (&page.show.name, &page.show.uri, tracks),
            Self::Track(track) => (&track.title, &track.uri, std::slice::from_ref(track)),
            Self::Episode(_) => return None,
        })
    }
}

#[derive(Clone)]
struct Jobs {
    api: ApiClient,
    user: Option<String>,
    tracks: Arc<Mutex<HashMap<String, Track>>>,
}

impl Jobs {
    fn new(session: &AuthSession) -> Self {
        Self {
            api: ApiClient::from_session(session),
            user: session.username(),
            tracks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    async fn fetch(&self, route: &Route) -> Result<Page, SpotifyError> {
        let uri = route.0.as_str();
        let pf = Pathfinder::new(self.api.clone());
        let sp = SpClient::new(self.api.clone());
        let page = if uri == LIKED {
            Page::List(catalog::load_liked_songs_for(&sp, &self.api, self.user.as_deref()).await?)
        } else if uri.starts_with("spotify:playlist:") {
            Page::List(catalog::load_playlist_for(&sp, &self.api, uri, self.user.as_deref()).await?)
        } else if uri.starts_with("spotify:album:") {
            Page::Album(catalog::load_album(&pf, uri).await?)
        } else if uri.starts_with("spotify:artist:") {
            Page::Artist(catalog::load_artist(&pf, uri).await?)
        } else if uri.starts_with("spotify:show:") {
            let show = podcast::load_show(&pf, uri, 0, 40).await?;
            let tracks = show.episodes.iter().map(Episode::as_track).collect();
            Page::Show(show, tracks)
        } else if uri.starts_with("spotify:episode:") {
            Page::Episode(podcast::load_episode(&pf, uri).await?)
        } else {
            Page::Track(catalog::load_track(&pf, uri).await?)
        };
        if let Ok(mut cache) = self.tracks.lock() {
            if let Some((_, _, tracks)) = page.playback() {
                for track in tracks { cache.insert(track.uri.clone(), track.clone()); }
            } else if let Page::Episode(episode) = &page {
                let track = episode.as_track();
                cache.insert(track.uri.clone(), track);
            }
        }
        Ok(page)
    }
}

#[path = "../../rustify/src/connect/mod.rs"]
mod receiver;

pub use receiver::{ConnectState, Receiver, RemoteTrackView, ClusterView, DeviceView, RemotePlayerView, RemoteRestrictions, DeviceKind};

/// Starts the shared receiver on an entered Tokio runtime.
pub fn spawn(session: AuthSession, player: Player, enabled:bool) -> Receiver {
    let jobs = Jobs::new(&session);
    let device_id = user_data::stable_device_id();
    Receiver::spawn(session, jobs, player, device_id, enabled, true)
}
