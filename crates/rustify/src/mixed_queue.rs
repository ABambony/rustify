//! Routing and selection for the authenticated app's existing desktop queue.
//! This handles track descriptors only, not service sessions or media bytes.
use crate::{local_files, Track};
use rustify_player::{UpcomingItem, UpcomingSource};
use std::collections::HashSet;

const MAX_BATCH: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Destination<'a> {
    Desktop,
    ExistingRemote(&'a str),
    LocalFileOnRemote,
}

pub(super) fn destination<'a>(uri: &str, remote: Option<&'a str>) -> Destination<'a> {
    match remote {
        Some(_) if local_files::is_playable_local(uri) => Destination::LocalFileOnRemote,
        Some(id) => Destination::ExistingRemote(id),
        None => Destination::Desktop,
    }
}

/// If the desktop player is idle, start the next explicit queue item instead
/// of unexpectedly replacing the queue with the usual Liked Songs fallback.
pub(super) fn first_explicit(upcoming: &[UpcomingItem]) -> Option<usize> {
    upcoming.iter().position(|item| matches!(item.source, UpcomingSource::UserQueue(_)))
}

/// Only local, playable rows, in display order; skip duplicates already in
/// the explicit queue (not the current playlist's automatic continuation).
pub(super) fn batch<'a>(files: &'a [Track], upcoming: &[UpcomingItem]) -> Vec<&'a Track> {
    let mut seen: HashSet<&str> = upcoming.iter()
        .filter(|item| matches!(item.source, UpcomingSource::UserQueue(_)))
        .map(|item| item.track.uri.as_str()).collect();
    files.iter()
        .filter(|track| track.is_playable() && local_files::is_playable_local(&track.uri))
        .filter(|track| seen.insert(track.uri.as_str()))
        .take(MAX_BATCH)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use rustify_player::QueueModel;

    fn ordinary(uri: &str) -> Track {
        local_files::LocalFile {
            uri: uri.into(), path: PathBuf::from("synthetic.wav"), title: "Test item".into(),
            artist: String::new(), album: String::new(), duration_ms: 1000,
        }.as_track()
    }

    #[test]
    fn local_ids_never_route_to_a_remote_player() {
        assert_eq!(destination("spotify:local:sample", None), Destination::Desktop);
        assert_eq!(destination("spotify:local:sample", Some("synthetic")), Destination::LocalFileOnRemote);
        assert_eq!(destination("file:///not-read.wav", Some("synthetic")), Destination::LocalFileOnRemote);
        assert_eq!(destination("spotify:track:test-never-resolved", Some("synthetic")),
            Destination::ExistingRemote("synthetic"));
    }

    #[test]
    fn adds_only_local_visible_rows_without_replacing_the_mixed_desktop_queue() {
        let existing = ordinary("spotify:track:already-in-queue-fake");
        let prime = ordinary("spotify:track:current-context-fake");
        let after = ordinary("spotify:track:later-in-context-fake");
        let a = ordinary("spotify:local:one");
        let b = ordinary("spotify:local:two");
        let mut unavailable = ordinary("spotify:local:unavailable");
        unavailable.playable = false;
        let candidates = [a.clone(), b.clone(), b.clone(), unavailable, existing.clone()];
        let mut q = QueueModel::new();
        q.set_context("Fixture".into(), "synthetic-local-context".into(), vec![prime.clone(), after.clone()], 0);
        q.add_to_queue(existing.clone());
        q.add_to_queue(a.clone());
        let upcoming = [
            UpcomingItem { track: existing.clone(), source: UpcomingSource::UserQueue(0) },
            UpcomingItem { track: a.clone(), source: UpcomingSource::UserQueue(1) },
        ];
        assert_eq!(first_explicit(&upcoming), Some(0));
        assert_eq!(first_explicit(&[]), None);
        let added = batch(&candidates, &upcoming);
        assert_eq!(added.iter().map(|track| track.uri.as_str()).collect::<Vec<_>>(), vec![b.uri.as_str()]);
        for t in added { q.add_to_queue(t.clone()) }
        assert_eq!(q.current_track().unwrap().uri, prime.uri);
        for expected in [existing, a, b, after] {
            assert_eq!(q.next_track(false).unwrap().uri, expected.uri);
        }
    }
}
