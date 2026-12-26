//! Isolated two-endpoint scenarios exercising the exact controller route used by
//! the iOS bridge. No account, credentials, network, audio or copied media.
use super::connect_controller::*;
use rustify_connect::{ClusterView, ConnectState, DeviceView, RemotePlayerView, RemoteTrackView};
use rustify_core::catalog::Track;
use rustify_player::PlayerState;
use serde_json::{json, Value};

const PHONE: &str = "fixture-iphone";
const DESKTOP: &str = "fixture-desktop";

fn track(id: u8, title: &str) -> RemoteTrackView {
    RemoteTrackView {
        uri: format!("spotify:track:{id:022}"),
        uid: format!("occurrence-{id}"),
        metadata: [("title".into(), title.into()), ("artist_name".into(), "Test oscillator".into())].into(),
        ..Default::default()
    }
}

fn fixture() -> ConnectState {
    ConnectState {
        local_id: PHONE.into(),
        enabled: true,
        connected: true,
        revision: 1,
        cluster: Some(ClusterView {
            active_device_id: DESKTOP.into(),
            devices: [PHONE, DESKTOP].iter().map(|id| DeviceView {
                id: (*id).into(),
                name: if *id == PHONE {"Synthetic phone"} else {"Synthetic desktop"}.into(),
                can_transfer: true,
                can_be_controlled: true,
                can_play: true,
                is_self: *id == PHONE,
                is_active: *id == DESKTOP,
                volume_raw: 32768,
                ..Default::default()
            }).collect(),
            player: RemotePlayerView {
                track: track(1, "Signal start"),
                next: vec![track(2, "Signal next")],
                playback_id: "remote-occurrence-1".into(),
                session_id: "fixture-session".into(),
                is_playing: true,
                is_paused: false,
                timestamp_ms: 10_000,
                position_ms: 25_000,
                duration_ms: 180_000,
                playback_speed: 1.0,
                ..Default::default()
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

// This represents the observed cluster notification (not command acceptance).
fn observed_handoff(state: &mut ConnectState, device: &str) {
    state.revision += 1;
    let cluster = state.cluster.as_mut().unwrap();
    cluster.active_device_id = device.into();
    for d in &mut cluster.devices { d.is_active = d.id == device; }
}

fn routed_command(state: &ConnectState, local: &PlayerState, action: &str, data: Value) -> Command {
    let Target::Remote(id) = select_target(state, local) else { panic!("Expected remote authority"); };
    remote_command(state, &id, action, &data).unwrap().expect("Must be a remote command")
}

#[test]
fn confirmed_two_endpoint_transition_controls_only_the_observed_active_target() {
    let mut state = fixture();
    let local = PlayerState::default();
    assert_eq!(select_target(&state, &local), Target::Remote(DESKTOP.into()));
    let initial = remote_snapshot(&state, 11_000, true, false).unwrap();
    assert_eq!(initial["remote_device_id"], DESKTOP);
    assert_eq!(initial["track"]["title"], "Signal start");
    assert_eq!(initial["upcoming"][0]["title"], "Signal next");
    assert_eq!(initial["position_ms"], 26_000);
    assert_eq!(initial["playing"], true);

    // After requesting transfer to the phone, but before observing the actual
    // handoff, keep targeting the old endpoint; never advertise the new one.
    assert!(!confirmed_transfer(&state, PHONE));
    let cmd = routed_command(&state, &local, "toggle_pause", json!({}));
    assert!(cmd.url.ends_with(&format!("/pause?device_id={DESKTOP}")));
    assert!(!cmd.post);

    observed_handoff(&mut state, PHONE);
    assert!(confirmed_transfer(&state, PHONE));
    assert_eq!(select_target(&state, &local), Target::Local);
    assert!(remote_snapshot(&state, 12_000, true, false).is_none());
    assert!(remote_command(&state, DESKTOP, "next", &json!({})).is_err(),
        "An outdated controller must not hit the previously selected endpoint");
    assert!(!confirmed_transfer(&state, DESKTOP));

    observed_handoff(&mut state, DESKTOP);
    assert!(confirmed_transfer(&state, DESKTOP));
    let next = routed_command(&state, &local, "next", json!({}));
    assert!(next.post);
    assert!(next.url.ends_with(&format!("/next?device_id={DESKTOP}")));
    let seek = routed_command(&state, &local, "seek", json!({"position_ms":41_000}));
    assert!(seek.url.ends_with(&format!("/seek?device_id={DESKTOP}&position_ms=41000")));
    let volume = routed_command(&state, &local, "volume", json!({"value":0.36}));
    assert!(volume.url.ends_with(&format!("/volume?device_id={DESKTOP}&volume_percent=36")));
    // The subsequent observed state—not request success—changes the track.
    let p = &mut state.cluster.as_mut().unwrap().player;
    p.track = track(2, "Signal next");
    p.position_ms = 41_000;
    p.is_paused = true;
    let current = remote_snapshot(&state, 18_000, true, false).unwrap();
    assert_eq!(current["track"]["title"], "Signal next");
    assert_eq!(current["position_ms"], 41_000);
    assert_eq!(current["playing"], false);
    assert_ne!(current["playback_generation"], initial["playback_generation"]);
    let resume = routed_command(&state, &local, "toggle_pause", json!({}));
    assert!(resume.url.ends_with(&format!("/play?device_id={DESKTOP}")));
}

#[test]
fn disconnected_or_rate_limited_remote_never_falls_through_to_local_controls() {
    let mut state = fixture();
    let local = PlayerState::default();
    let hold = remote_snapshot(&state, 11_000, true, true).unwrap();
    for key in ["remote_controls_available", "remote_volume_available", "remote_seek_available",
                "remote_skip_next_available", "remote_skip_prev_available", "remote_toggle_available"] {
        assert_eq!(hold[key], false, "{key} must be disabled under rate limit");
    }
    assert_eq!(hold["track"]["title"], "Signal start");
    state.connected = false;
    assert_eq!(select_target(&state, &local), Target::Remote(DESKTOP.into()));
    assert!(!confirmed_transfer(&state, DESKTOP));
    assert!(remote_command(&state, DESKTOP, "toggle_pause", &json!({})).is_err());
    assert_eq!(remote_snapshot(&state, 11_000, true, false).unwrap()["playing"], false);
}

#[test]
fn unavailable_device_and_track_restrictions_are_not_false_success() {
    let mut state = fixture();
    let cluster = state.cluster.as_mut().unwrap();
    let d = cluster.devices.iter_mut().find(|d| d.id == DESKTOP).unwrap();
    d.disable_volume = true;
    cluster.player.restrictions.seek = true;
    cluster.player.restrictions.skip_next = true;
    for (command, args) in [("volume",json!({"value":0.1})), ("seek",json!({"position_ms":1234})),
                             ("next",json!({})), ("ab_repeat",json!({}))] {
        assert!(remote_command(&state, DESKTOP, command, &args).is_err(), "{command} is unavailable");
    }
    assert!(remote_command(&state, PHONE, "previous", &json!({})).is_err());
    let snapshot = remote_snapshot(&state, 11_000, true, false).unwrap();
    for k in ["remote_volume_available","remote_seek_available","remote_skip_next_available"] {
        assert_eq!(snapshot[k], false);
    }
    let cluster = state.cluster.as_mut().unwrap();
    cluster.devices.iter_mut().find(|d| d.id == DESKTOP).unwrap().is_offline = true;
    assert!(remote_command(&state, DESKTOP, "toggle_pause", &json!({})).is_err());
    assert!(!confirmed_transfer(&state, DESKTOP));
}

#[test]
fn local_test_source_does_not_become_a_spotify_network_command() {
    let state = fixture();
    let local = PlayerState {
        now_playing: Some(Track { uri: "spotify:local:fixture:oscillator".into(), ..Default::default() }),
        playing: true, paused: false, ..Default::default()
    };
    assert_eq!(select_target(&state, &local), Target::Local);
    assert!(remote_command(&state, DESKTOP, "play_track", &json!({
        "track":{"uri":"spotify:local:fixture:oscillator"}
    })).is_err());
}

#[test]
fn receiver_active_notification_does_not_confirm_stale_same_track_or_wrong_context() {
    let mut state=fixture();
    observed_handoff(&mut state,PHONE);
    let p=&mut state.cluster.as_mut().unwrap().player;
    p.is_paused=true;
    p.context_uri="spotify:playlist:0000000000000000000100".into();
    p.position_ms=81_000;
    let track=Track{uri:p.track.uri.clone(),..Default::default()};
    let context=p.context_uri.clone();
    assert!(confirmed_transfer(&state,PHONE));
    let mut local=PlayerState {now_playing:Some(track),paused:true,position_ms:4_000,
        context_uri:context.clone(),..Default::default()};
    assert!(!local_handoff_ready(&state,&local),"old local occurrence with same URI but wrong seek");
    local.position_ms=81_000;
    local.context_uri="spotify:playlist:0000000000000000000101".into();
    assert!(!local_handoff_ready(&state,&local),"matching track but wrong context");
    local.context_uri=context;
    local.audio_loading=true;
    assert!(!local_handoff_ready(&state,&local),"engine hasn't accepted playback");
    local.audio_loading=false;
    local.error=Some("local fixture unavailable".into());
    assert!(!local_handoff_ready(&state,&local),"no fake successful receiver activation");
    local.error=None;
    assert!(local_handoff_ready(&state,&local));
}

#[test]
fn remote_exact_context_duplicate_offset_requires_known_order() {
    let state=fixture();
    let id="spotify:track:0000000000000000000001";
    let context="spotify:playlist:0000000000000000000100";
    let mut request=json!({"uri":context,"tracks":[{"uri":id},{"uri":id}],"start":1,"context_order_known":true});
    let cmd=remote_command(&state,DESKTOP,"play_context",&request).unwrap().unwrap();
    assert_eq!(cmd.body["offset"]["position"],1);
    assert_eq!(cmd.body["context_uri"],context);
    request["context_order_known"]=json!(false);
    assert!(remote_command(&state,DESKTOP,"play_context",&request).is_err(),
        "unknown context order cannot accurately select a duplicate occurrence");
}

#[test]
fn idle_endpoint_has_no_fake_active_track_and_only_start_commands_are_eligible() {
    let mut state=fixture();
    observed_handoff(&mut state,"");
    let local=PlayerState::default();
    assert_eq!(select_target(&state,&local),Target::Local);
    assert!(remote_snapshot(&state,11_000,true,false).is_none());
    assert!(!confirmed_transfer(&state,DESKTOP));
    assert!(remote_command(&state,DESKTOP,"next",&json!({})).is_err(),"idle device has no active queue to skip");
    let cmd=remote_command(&state,DESKTOP,"play_track",&json!({"track":{"uri":"spotify:track:0000000000000000000001"}})).unwrap().unwrap();
    assert_eq!(cmd.body["uris"][0],"spotify:track:0000000000000000000001");
    assert!(cmd.url.ends_with(&format!("/play?device_id={DESKTOP}")));
}

#[test]
fn filtered_remote_order_and_start_position_are_never_silently_changed(){
    let state=fixture();
    let a="spotify:track:0000000000000000000001";
    let b="spotify:track:0000000000000000000002";
    let episode="spotify:episode:0000000000000000000003";
    let mut input=json!({"uri":"spotify:playlist:0000000000000000000100","tracks":[{"uri":a},{"uri":episode,"duration_ms":100000},{"uri":b},{"uri":b}],
        "start":1,"explicit_track_list":true,"start_position_ms":81000});
    let cmd=remote_command(&state,DESKTOP,"play_context",&input).unwrap().unwrap();
    assert_eq!(cmd.body["uris"],json!([episode,b,b]));
    assert_eq!(cmd.body["position_ms"],81000);
    assert!(cmd.body.get("context_uri").is_none());
    input["tracks"][2]["uri"]=json!("spotify:local:fixture");
    assert!(remote_command(&state,DESKTOP,"play_context",&input).is_err());
    input["tracks"][2]["uri"]=json!(b);input["start_position_ms"]=json!(100000);
    assert!(remote_command(&state,DESKTOP,"play_context",&input).is_err());
}

#[test]
fn remote_seek_on_same_device_rejects_old_track_generation(){
    let mut state=fixture();
    let generation=remote_snapshot(&state,11000,true,false).unwrap()["playback_generation"].as_u64().unwrap();
    let initial=json!({"position_ms":123,"expected_generation":generation});
    assert!(remote_command(&state,DESKTOP,"seek",&initial).is_ok());
    let p=&mut state.cluster.as_mut().unwrap().player;
    p.track.uri="spotify:track:0000000000000000000009".into();
    assert!(remote_command(&state,DESKTOP,"seek",&initial).unwrap_err().contains("Playback changed"));
    let latest=remote_snapshot(&state,11000,true,false).unwrap()["playback_generation"].as_u64().unwrap();
    assert!(remote_command(&state,DESKTOP,"seek",&json!({"position_ms":123,"expected_generation":latest})).is_ok());
}
