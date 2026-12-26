use rustify_core::catalog::Track;
use rustify_core::mix::{self, Beatmatch, FxStyle, Grid, LoopStyle, Preset, Song, Transition};
use rustify_core::{ApiClient, AuthSession, SpClient};
use rustify_player::{Player, PlayerCommand, PlayerState, RepeatMode, UpcomingSource};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, PartialEq, Eq)]
struct Pair {
    context: String, generation: u64, revision: u64, upcoming: u64,
    from: String, next: UpcomingSource, to: String,
}

#[derive(Clone, PartialEq)]
struct Profile {
    transition: Transition, pairs: HashMap<String, Transition>,
}

struct ProfileEntry {
    revision: u64,
    profile: Option<Profile>,
}

#[derive(Default)]
struct State {
    // Exact context, not the most recently received UI request. A disabled
    // profile is retained as a revision tombstone against delayed enables.
    profiles: HashMap<String, ProfileEntry>,
    pair: Option<Pair>,
    serial: u64,
}

impl State {
    fn profile(&self, context: &str) -> Option<&Profile> {
        self.profiles.get(context).and_then(|entry| entry.profile.as_ref())
    }

    /// Return (accepted, active pair invalidated). An old context's edit
    /// may be saved but is never allowed to silence a different active pair.
    fn accept(&mut self, context: String, revision: u64, profile: Option<Profile>) -> (bool, bool) {
        let previous = self.profiles.get(&context);
        if previous.is_some_and(|entry| entry.revision >= revision) { return (false, false); }
        let changed = previous.and_then(|entry| entry.profile.as_ref()) != profile.as_ref();
        let invalidates = changed && self.pair.as_ref().is_some_and(|pair| pair.context == context);
        self.profiles.insert(context, ProfileEntry { revision, profile });
        if invalidates {
            self.serial = self.serial.wrapping_add(1);
            self.pair = None;
        }
        (true, invalidates)
    }
}

#[derive(Clone, Default)]
pub struct Mixer(Arc<Mutex<State>>);

fn mixable(t: &Track) -> bool {
    t.is_playable() && t.narration.is_none() && t.duration_ms >= 1250 &&
        (t.uri.starts_with("spotify:track:") || t.uri.starts_with("spotify:local:"))
}

fn next_pair(state: &PlayerState, whole: bool) -> Option<(Pair, Track, Track)> {
    if whole || !state.auto_advance || state.repeat == RepeatMode::Track { return None; }
    let a = state.now_playing.as_ref()?;
    let b = state.upcoming.iter().find(|i| i.track.is_playable())?;
    // Smart Shuffle suggestions have no canonical playlist occurrence. The
    // reported context index may instead refer to the preceding own song.
    if state.is_suggested(&a.uri) || state.is_suggested(&b.track.uri) { return None; }
    let follows = match b.source {
        UpcomingSource::Context(n) => n == state.context_index + 1,
        UpcomingSource::Autoplay(_) => !state.shuffle,
        UpcomingSource::UserQueue(_) => false,
    };
    if !follows || !mixable(a) || !mixable(&b.track) { return None; }
    Some((Pair { context: state.context_uri.clone(), generation: state.playback_generation,
        revision: state.context_revision, upcoming: state.upcoming_revision,
        from: a.uri.clone(), next: b.source, to: b.track.uri.clone() }, a.clone(), b.track.clone()))
}

impl Mixer {
    /// Installs a preference, without downloading metadata or touching an
    /// unrelated playlist. The next authoritative local player_state supplies
    /// the actual upcoming pair and the current whole-track timer state.
    pub fn prepare(&self, player: Player, context: String, options: &Value) -> Result<bool, String> {
        if context.is_empty() || context.len() > 1024 { return Err("Invalid Mix context".into()); }
        let revision = options["profile_revision"].as_u64().filter(|r| *r > 0).ok_or("Missing Mix profile revision")?;
        let enabled = options.get("enabled").and_then(Value::as_bool).ok_or("Missing Mix setting")?;
        let profile = if enabled {
            let transition = transition_from(options)?;
            let mut pairs = HashMap::new();
            if let Some(values) = options.get("pairs").and_then(Value::as_object) {
                for (key, value) in values { pairs.insert(key.clone(), transition_from(value)?); }
            }
            Some(Profile { transition, pairs })
        } else { None };
        let mut state = self.0.lock().unwrap();
        let (accepted, invalidates) = state.accept(context.clone(), revision, profile);
        if invalidates {
            player.send(PlayerCommand::SetMix { context_uri: context, blends: HashMap::new() });
        }
        Ok(accepted)
    }

    /// The actual adjacent engine pair, not the original playlist windows.
    /// Every new queue revision invalidates an in-flight response. The engine
    /// independently checks occurrence and source again when installing it.
    pub fn maintain(&self, runtime: &tokio::runtime::Runtime, session: AuthSession,
                    player: Player, whole: bool) {
        let audio = player.snapshot();
        let mut state = self.0.lock().unwrap();
        let pair = next_pair(&audio, whole).filter(|(key, _, _)| state.profile(&key.context).is_some());
        let chosen = pair.as_ref().map(|(key, _, _)| key);
        if state.pair.as_ref() == chosen { return; }
        state.serial = state.serial.wrapping_add(1);
        let serial = state.serial;
        state.pair = chosen.cloned();
        player.send(PlayerCommand::SetMix { context_uri: audio.context_uri.clone(), blends: HashMap::new() });
        let Some((key, a, b)) = pair else { return; };
        let Some(profile) = state.profile(&key.context).cloned() else { return; };
        drop(state);
        let mixer = self.clone();
        runtime.spawn(async move {
            let sp = SpClient::new(ApiClient::from_session(&session));
            let uris = [a.uri.clone(), b.uri.clone()];
            let (tempos, ag, bg) = tokio::join!(sp.tempos(&uris), sp.grid(&a.uri), sp.grid(&b.uri));
            let tempos = tempos.unwrap_or_default();
            let ag = ag.ok(); let bg = bg.ok();
            let first = Song { duration_ms: a.duration_ms, bpm: tempos.get(&a.uri).map_or(0., |t| t.bpm), grid: ag.as_ref() };
            let second = Song { duration_ms: b.duration_ms, bpm: tempos.get(&b.uri).map_or(0., |t| t.bpm), grid: bg.as_ref() };
            let option = profile.pairs.get(&format!("{} {}", a.uri, b.uri)).unwrap_or(&profile.transition);
            let blend = mix::plan(&first, &second, Some(option));
            let state = mixer.0.lock().unwrap();
            if state.serial != serial || state.pair.as_ref() != Some(&key) ||
                next_pair(&player.snapshot(), false).as_ref().map(|(k, _, _)| k) != Some(&key) { return; }
            if let Some(blend) = blend {
                player.send(PlayerCommand::SetUpcomingMix { context_uri: key.context, generation: key.generation,
                    context_revision: key.revision, upcoming_revision: key.upcoming, from: key.from,
                    next: key.next, to: key.to, blend });
            }
        });
    }

    pub fn clear(&self) {
        let mut state = self.0.lock().unwrap();
        state.serial = state.serial.wrapping_add(1);
        state.pair = None; state.profiles.clear();
    }
}

#[test]
fn profiles_are_scoped_and_delayed_or_disabled_writes_cannot_clear_another_context() {
    let profile = Profile { transition: Transition::default(), pairs: HashMap::new() };
    let pair = Pair { context: "playlist:A".into(), generation: 1, revision: 1, upcoming: 1,
        from: "synthetic:a".into(), next: UpcomingSource::Context(1), to: "synthetic:b".into() };
    let mut state = State::default();
    assert_eq!(state.accept("playlist:A".into(), 2, Some(profile.clone())), (true, false));
    state.pair = Some(pair.clone());
    let epoch = state.serial;
    assert_eq!(state.accept("playlist:B".into(), 3, None), (true, false));
    assert!(state.profile("playlist:A").is_some());
    assert!(state.profile("playlist:B").is_none());
    assert!(state.pair.as_ref() == Some(&pair));
    assert_eq!(state.serial, epoch);
    assert_eq!(state.accept("playlist:A".into(), 1, None), (false, false));
    assert_eq!(state.accept("playlist:A".into(), 4, Some(profile.clone())), (true, false));
    assert!(state.pair.as_ref() == Some(&pair), "unchanged profile should not restart a plan");
    assert_eq!(state.accept("playlist:A".into(), 5, None), (true, true));
    assert!(state.pair.is_none() && state.profile("playlist:A").is_none());
    assert_ne!(state.serial, epoch);
    assert_eq!(state.accept("playlist:A".into(), 4, Some(profile.clone())), (false, false));
    assert_eq!(state.accept("playlist:B".into(), 6, Some(profile)), (true, false));
    assert!(state.profile("playlist:B").is_some());
    assert!(state.profile("playlist:A").is_none());
}

#[test]
fn mix_next_is_source_aware() {
    use rustify_player::UpcomingItem;
    use UpcomingSource::*;
    let song = |id: &str| Track { uri: format!("spotify:track:{id}"), playable: true,
        duration_ms: 120_000, ..Default::default() };
    let try_pair = |source, shuffle, whole, repeat| {
        let state = PlayerState { now_playing: Some(song("one")), context_index: 3,
            shuffle, repeat, auto_advance: true, upcoming: Arc::new(vec![UpcomingItem { source, track: song("two") }]),
            ..Default::default() };
        next_pair(&state, whole).is_some()
    };
    assert!(try_pair(Context(4), false, false, RepeatMode::Off));
    assert!(try_pair(Autoplay(0), false, false, RepeatMode::Off));
    assert!(!try_pair(Context(0), false, false, RepeatMode::Context));
    assert!(!try_pair(UserQueue(0), false, false, RepeatMode::Off));
    assert!(!try_pair(Autoplay(0), true, false, RepeatMode::Off));
    assert!(!try_pair(Context(4), false, true, RepeatMode::Off));
    assert!(!try_pair(Context(4), false, false, RepeatMode::Track));
}

#[test]
fn smart_shuffle_suggestions_do_not_masquerade_as_canonical_mix_pairs() {
    use rustify_player::UpcomingItem;
    let song = |id: &str| Track { uri: format!("spotify:track:{id}"), playable: true,
        duration_ms: 120_000, ..Default::default() };
    let first = song("first");
    let second = song("second");
    let mut state = PlayerState {
        now_playing: Some(first.clone()), context_index: 3, shuffle: true,
        smart_shuffle: true, auto_advance: true, repeat: RepeatMode::Off,
        upcoming: Arc::new(vec![UpcomingItem { source: UpcomingSource::Context(4), track: second.clone() }]),
        ..Default::default()
    };
    assert!(next_pair(&state, false).is_some(), "a real adjacent pair remains mixable");
    state.suggested = Arc::new([first.uri].into());
    state.before_suggested = Some("spotify:track:previous".into());
    assert!(next_pair(&state, false).is_none(), "reported context index is not the suggestion's position");
    state.before_suggested = None;
    state.suggested = Arc::new([second.uri].into());
    assert!(next_pair(&state, false).is_none(), "a suggested destination is not a playlist pair");
}

fn transition_from(options: &Value) -> Result<Transition, String> {
    let bars = options.get("bars").and_then(Value::as_u64).unwrap_or(8);
    if ![2, 4, 8, 16].contains(&bars) { return Err("Invalid Mix bar count".into()); }
    let preset = options.get("preset").and_then(Value::as_str).unwrap_or("auto");
    let preset: Option<Preset> = if preset == "auto" { None } else {
        Some(serde_json::from_value(Value::String(preset.to_string())).map_err(|_| "Invalid Mix preset")?)
    };
    let mut transition = preset.map(Preset::transition).unwrap_or_default();
    transition.bars = bars as u8;
    transition.beatmatch = if options.get("beatmatch").and_then(Value::as_bool).unwrap_or(true) {
        Beatmatch::Auto
    } else { Beatmatch::Off };
    if let Some(effect) = options.get("effect").and_then(Value::as_str) {
        transition.effect = serde_json::from_value::<FxStyle>(Value::String(effect.to_string()))
            .map_err(|_| "Invalid Mix effect")?;
    }
    if let Some(looping) = options.get("looping").and_then(Value::as_str) {
        transition.looping = serde_json::from_value::<LoopStyle>(Value::String(looping.to_string()))
            .map_err(|_| "Invalid Mix loop")?;
    }
    for (index, field) in ["shift_out", "shift_in"].iter().enumerate() {
        if let Some(shift) = options.get(*field) {
            let shift = shift.as_i64().filter(|v| (-32..=32).contains(v))
                .ok_or("Invalid Mix beat shift")?;
            transition.shift[index] = shift as i16;
        }
    }
    if let Some(value) = options.get("volume").and_then(Value::as_str) {
        transition.volume = serde_json::from_value(Value::String(value.to_string()))
            .map_err(|_| "Invalid Mix volume style")?;
    }
    if let Some(value) = options.get("eq").and_then(Value::as_str) {
        transition.eq = serde_json::from_value(Value::String(value.to_string()))
            .map_err(|_| "Invalid Mix EQ style")?;
    }
    if let Some(value) = options.get("filter").and_then(Value::as_str) {
        transition.filter = serde_json::from_value(Value::String(value.to_string()))
            .map_err(|_| "Invalid Mix filter style")?;
    }
    for (index, field) in ["start_out_ms", "start_in_ms"].iter().enumerate() {
        if let Some(value) = options.get(*field).filter(|v| !v.is_null()) {
            transition.start_ms[index] = Some(value.as_u64().filter(|v| *v <= 86_400_000)
                .ok_or("Invalid Mix start position")?);
        }
    }
    if let Some(curves) = options.get("curves").and_then(Value::as_object) {
        for (name, points) in curves {
            let target = match name.as_str() {
                "volume_out_curve" => &mut transition.volume_out_curve,
                "volume_in_curve" => &mut transition.volume_in_curve,
                "eq_out_curve" => &mut transition.eq_out_curve,
                "eq_in_curve" => &mut transition.eq_in_curve,
                "filter_out_curve" => &mut transition.filter_out_curve,
                "filter_in_curve" => &mut transition.filter_in_curve,
                _ => return Err("Invalid Mix curve name".into()),
            };
            let points = points.as_array().ok_or("Invalid Mix curve")?;
            if points.len() > 8 { return Err("Too many Mix curve points".into()); }
            if points.len() < 2 { continue; }
            let mut sorted = Vec::with_capacity(8);
            for point in points {
                let position = point.get("position").and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                    .ok_or("Invalid Mix curve position")?;
                let value = point.get("value").and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                    .ok_or("Invalid Mix curve value")?;
                sorted.push(json!({ "position": position, "value": value }));
            }
            sorted.sort_by(|a, b| a["position"].as_f64().unwrap_or(0.)
                .total_cmp(&b["position"].as_f64().unwrap_or(0.)));
            let len = sorted.len();
            sorted.resize(8, json!({ "position": 0., "value": 0. }));
            *target = Some(serde_json::from_value(json!({ "points": sorted, "len": len }))
                .map_err(|_| "Invalid Mix curve")?);
        }
    }
    Ok(transition)
}

pub fn preview(runtime: &tokio::runtime::Runtime, session: AuthSession,
               first: Track, second: Track, options: &Value, player: Option<Player>) -> Result<Value, String> {
    let transition = transition_from(options)?;
    let sp = SpClient::new(ApiClient::from_session(&session));
    let uris = [first.uri.clone(), second.uri.clone()];
    let (tempos, out_grid, in_grid) = runtime.block_on(async {
        tokio::join!(sp.tempos(&uris),
                     sp.grid(&first.uri), sp.grid(&second.uri))
    });
    let tempos = tempos.unwrap_or_default();
    let out_grid = out_grid.unwrap_or_default();
    let in_grid = in_grid.unwrap_or_default();
    let outgoing = Song {
        duration_ms: first.duration_ms,
        bpm: tempos.get(&first.uri).map_or(0., |tempo| tempo.bpm),
        grid: Some(&out_grid),
    };
    let incoming = Song {
        duration_ms: second.duration_ms,
        bpm: tempos.get(&second.uri).map_or(0., |tempo| tempo.bpm),
        grid: Some(&in_grid),
    };
    let blend = mix::plan(&outgoing, &incoming, Some(&transition));
    if let Some(player) = player {
        let blend = blend.as_ref().ok_or("No transition to preview")?;
        player.send(PlayerCommand::PreviewMix {
            songs: [(first.uri.clone(), first.duration_ms),
                    (second.uri.clone(), second.duration_ms)],
            blend: *blend,
        });
    }
    let beats = |grid: &Grid| grid.beats.iter()
        .map(|(at, bar)| json!({ "at_ms": at, "bar": bar })).collect::<Vec<_>>();
    let out_beats = beats(&out_grid);
    let in_beats = beats(&in_grid);
    Ok(json!({
        "leave_ms": blend.as_ref().map(|b| b.leave_ms),
        "enter_ms": blend.as_ref().map(|b| b.enter_ms),
        "length_ms": blend.as_ref().map(|b| b.length_ms),
        "out_duration_ms": first.duration_ms,
        "in_duration_ms": second.duration_ms,
        "out_wave": &out_grid.wave,
        "in_wave": &in_grid.wave,
        "out_beats": out_beats,
        "in_beats": in_beats,
    }))
}
