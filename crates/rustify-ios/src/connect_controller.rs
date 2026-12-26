//! Authoritative target and remote transport. Never fetch media or poll HTTP for UI.
use rustify_connect::{ConnectState, RemoteTrackView};
use rustify_core::catalog::{AlbumRef, ArtistRef, ImageSet, ImageSource, Track};
use rustify_player::PlayerState;
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub(super) fn device_id_valid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn spotify_uri(uri: &str, kinds: &[&str]) -> bool {
    let Some((kind, id)) = uri.rsplit_once(':') else { return false; };
    kinds.contains(&kind) && id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn track_uri(uri: &str) -> bool { spotify_uri(uri, &["spotify:track", "spotify:episode"]) }
pub(super) fn local_media(uri: &str) -> bool { uri.starts_with("spotify:local:") || uri.starts_with("file:") || uri.starts_with("local:") }

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Target { Local, Remote(String) }

pub(super) fn select_target(state: &ConnectState, local: &PlayerState) -> Target {
    // A retained paused local-file session must still resume locally. Local
    // media has no remote representation or public Connect transfer endpoint.
    if local.now_playing.as_ref().is_some_and(|t| local_media(&t.uri)) { return Target::Local; }
    match state.cluster.as_ref().filter(|c| c.active_is_remote(&state.local_id)) {
        Some(c) => Target::Remote(c.active_device_id.clone()),
        None => Target::Local,
    }
}
pub(super) fn remote_controls_available(state: &ConnectState) -> bool {
    state.connected && state.cluster.as_ref().is_some_and(|c|
        c.active().is_some_and(|d| d.can_be_controlled && !d.is_offline) && !c.player.restrictions.remote_control)
}
fn mv(t: &RemoteTrackView, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k|t.metadata.get(*k).filter(|v|!v.is_empty()).cloned())
}
fn metadata_track(t: &RemoteTrackView, duration: u64) -> Option<Track> {
    if !track_uri(&t.uri) { return None; }
    let title=mv(t,&["title","name","track_name"]).unwrap_or_else(||"Track".into());
    let artist_names=mv(t,&["artist_name","artist_names","artist"]).unwrap_or_default();
    let artist_uri=if t.artist_uri.is_empty(){mv(t,&["artist_uri"]).unwrap_or_default()}else{t.artist_uri.clone()};
    let album_uri=if t.album_uri.is_empty(){mv(t,&["album_uri"]).unwrap_or_default()}else{t.album_uri.clone()};
    let album_name=mv(t,&["album_title","album_name"]).unwrap_or_default();
    let artists=if spotify_uri(&artist_uri,&["spotify:artist"])&&!artist_names.is_empty(){vec![ArtistRef{uri:artist_uri,name:artist_names.clone()}]}else{vec![]};
    let album=spotify_uri(&album_uri,&["spotify:album"]).then_some(AlbumRef{uri:album_uri,name:album_name});
    let art_url=mv(t,&["image_url","image_uri","image"]).and_then(|s| {
        let id=s.strip_prefix("spotify:image:").or_else(||s.strip_prefix("https://i.scdn.co/image/"))?;
        (id.len()==40 && id.bytes().all(|b|b.is_ascii_hexdigit())).then(||format!("https://i.scdn.co/image/{id}"))
    });
    let art=ImageSet{sources:art_url.map(|url|vec![ImageSource{url,width:Some(640),height:Some(640)}]).unwrap_or_default()};
    let duration_ms=mv(t,&["duration"]).and_then(|s|s.parse().ok()).filter(|n|*n>0).unwrap_or(duration);
    Some(Track{uri:t.uri.clone(),title,artist_names,artists,album,duration_ms,art,playable:true,..Default::default()})
}
fn occurrence(c:&rustify_connect::ClusterView)->u64{
    let p=&c.player;let mut hash=DefaultHasher::new();
    (&c.active_device_id,&p.playback_id,&p.session_id,&p.track.uri,&p.track.uid).hash(&mut hash);hash.finish()
}
/// Public state has no playback/occurrence ID. Treat a changed provider event
/// as a new command generation conservatively, without claiming a track ended.
pub(super) fn command_generation(c:&rustify_connect::ClusterView)->u64{
    let p=&c.player;let mut h=DefaultHasher::new();occurrence(c).hash(&mut h);
    if p.playback_id.is_empty()&&p.track.uid.is_empty(){c.changed_timestamp_ms.hash(&mut h);}
    h.finish()
}
pub(super) fn requires_same_occurrence(action:&str)->bool{matches!(action,"toggle_pause"|"play"|"pause"|"next"|"previous"|"seek")}
pub(super) fn remote_snapshot(state:&ConnectState, now_ms:u64, auto_advance:bool, controls_on_hold:bool)->Option<Value> {
    let c=state.cluster.as_ref().filter(|c|c.active_is_remote(&state.local_id))?;
    let p=&c.player; let d=c.active();
    let allowed=remote_controls_available(state)&&!controls_on_hold;
    let track=metadata_track(&p.track,p.duration_ms.max(0) as u64);
    let context_name=["context_description","context_title"].iter().find_map(|k|p.context_metadata.get(*k).or_else(||p.page_metadata.get(*k)).filter(|v|!v.is_empty())).cloned().unwrap_or_else(||"Spotify Connect".into());
    let occurrence=occurrence(c);let generation=command_generation(c);
    let playing=state.connected && !p.is_buffering && p.is_active_playing() && track.is_some();
    let position=if playing {p.position_at(now_ms)} else {(p.position_ms.max(0) as u64).min(p.duration_ms.max(0) as u64)};
    Some(json!({"track":track,"context_uri":p.context_uri,"context_label":context_name,
        "playing":playing,"transport_on":state.connected&&p.is_active_playing(),"speed":if p.playback_speed>0.{Some(p.playback_speed)}else{None},"loading":state.connected&&p.is_buffering,"position_ms":position,"duration_ms":p.duration_ms.max(0),
        "playback_generation":generation,"finished_serial":occurrence,"mixing_from_uri":null,
        "shuffle":p.shuffle,"repeat":if p.repeat_track{"track"}else if p.repeat_context{"context"}else{"off"},
        "error":null,"upcoming":p.next.iter().take(50).filter_map(|t|metadata_track(t,0)).collect::<Vec<_>>(),
        "volume":d.map(|d|d.volume()).unwrap_or(0.),"ab_repeat":"off","ab_repeat_available":false,
        "auto_advance":auto_advance,"dj_speaking":false,"remote_device_id":c.active_device_id,
        "remote_device_name":d.map(|d|&d.name),"remote_controls_available":allowed,
        "remote_volume_available":allowed&&d.is_some_and(|d|!d.disable_volume),"remote_seek_available":allowed&&!p.restrictions.seek,
        "remote_skip_next_available":allowed&&!p.restrictions.skip_next,"remote_skip_prev_available":allowed&&!p.restrictions.skip_prev,
        "remote_toggle_available":allowed&&if p.is_active_playing(){!p.restrictions.pause}else{!p.restrictions.resume},
        "remote_shuffle_available":allowed&&!p.restrictions.shuffle,"remote_repeat_available":allowed&&!p.restrictions.repeat}))
}
#[derive(Debug,PartialEq,Eq)]
pub(super) struct Command { pub post:bool, pub url:String, pub body:Value }
fn command(target:&str,endpoint:&str,params:&str,post:bool,body:Value)->Command{
 let extra=if params.is_empty(){String::new()}else{format!("&{params}")};
 Command{post,url:format!("https://api.spotify.com/v1/me/player/{endpoint}?device_id={target}{extra}"),body}
}
fn valid_track(input:&Value)->Result<&str,String>{
 input["track"]["uri"].as_str().filter(|s|track_uri(s)).ok_or_else(||"This item cannot play on a Spotify device".into())
}
fn start_position(input:&Value,track:&Value)->Result<Option<u64>,String>{
    let Some(raw)=input.get("start_position_ms")else{return Ok(None);};
    let ms=raw.as_u64().filter(|n|*n<=i32::MAX as u64).ok_or("Invalid start position")?;
    if track["duration_ms"].as_u64().is_some_and(|d|d>0&&ms>=d){return Err("Start position exceeds item duration.".into());}
    Ok(Some(ms))
}
pub(super) fn routed(action:&str)->bool {matches!(action,"toggle_pause"|"play"|"pause"|"next"|"previous"|"seek"|"volume"|"shuffle"|"repeat"|"play_track"|"play_context"|"queue_add"|"play_upcoming"|"queue_move"|"queue_next"|"ab_repeat"|"mix_audition"|"dj_start"|"dj_request"|"dj_more")}
pub(super) fn remote_command(state:&ConnectState,target:&str,action:&str,input:&Value)->Result<Option<Command>,String>{
 if !routed(action){return Ok(None);}
 let cluster=state.cluster.as_ref().ok_or("Spotify has not confirmed available playback devices.")?;
 let idle=cluster.active_device_id.is_empty()&&matches!(action,"play_track"|"play_context");
 if cluster.active_device_id!=target&&!idle{return Err("Playback moved to another device. Choose the current device and try again.".into());}
 let permitted=if idle {state.connected&&cluster.device(target).is_some_and(|d|!d.is_offline&&d.can_be_controlled&&d.can_play)}
     else{remote_controls_available(state)};
 if !device_id_valid(target)||!permitted{return Err("The selected Spotify device is not available for remote control.".into());}
 let p=&cluster.player; let r=p.restrictions;
 let blocked=||Err("This action is not available on the active Spotify device.".to_string());
 let put=|endpoint:&str,params:&str|command(target,endpoint,params,false,json!({}));
 let empty_post=|endpoint:&str|command(target,endpoint,"",true,json!({}));
 let out=match action{
  "toggle_pause"|"play"|"pause"=>{let pause=if action=="toggle_pause"{p.is_active_playing()}else{action=="pause"};
   if (pause&&r.pause)||(!pause&&r.resume){return blocked();} put(if pause{"pause"}else{"play"},"")},
  "next"=>{if r.skip_next{return blocked();}empty_post("next")},
  "previous"=>{if r.skip_prev{return blocked();}empty_post("previous")},
  "seek"=>{if r.seek{return blocked();}
    if input.get("expected_generation").and_then(Value::as_u64).is_some_and(|g|g!=command_generation(cluster)){
        return Err("Playback changed. Seek again on the current track.".into());
    }
    let ms=input["position_ms"].as_u64().filter(|n|*n<=p.duration_ms.max(0) as u64).ok_or("Invalid seek position")?;put("seek",&format!("position_ms={ms}"))},
  "volume"=>{if cluster.active().is_none_or(|d|d.disable_volume){return blocked();}let n=input["value"].as_f64().filter(|n|(0.0..=1.0).contains(n)).ok_or("Invalid volume")?;put("volume",&format!("volume_percent={}",(n*100.).round() as u8))},
  "shuffle"=>{if r.shuffle{return blocked();}put("shuffle",&format!("state={}",!p.shuffle))},
  "repeat"=>{if r.repeat{return blocked();}let next=if p.repeat_track{"off"}else if p.repeat_context{"track"}else{"context"};put("repeat",&format!("state={next}"))},
  "play_track"=>{if r.resume{return blocked();}let mut body=json!({"uris":[valid_track(input)?]});
    if let Some(ms)=start_position(input,&input["track"])?{body["position_ms"]=json!(ms);}
    command(target,"play","",false,body)},
  "play_context"=>{if r.resume{return blocked();}let tracks=input["tracks"].as_array().ok_or("Missing tracks")?;
   let start=input["start"].as_u64().unwrap_or(0) as usize;
   let selected_track=tracks.get(start).ok_or("Selected item is unavailable")?;
   let selected=selected_track["uri"].as_str().filter(|u|track_uri(u)).ok_or("This item cannot play on a Spotify device")?;
   let context=input["uri"].as_str().unwrap_or("");
   let explicit=input["explicit_track_list"].as_bool()==Some(true);
   let mut body=if !explicit&&spotify_uri(context,&["spotify:album","spotify:playlist"]){
    let exact=input["context_order_known"].as_bool()==Some(true);
    let duplicates=tracks.iter().filter(|t|t["uri"]==selected).count()>1;
    if duplicates&&!exact{return Err("The selected song occurs more than once in this reordered list. Use the original album or playlist order.".into());}
    let offset=if exact{json!({"position":start})}else{json!({"uri":selected})};
    json!({"context_uri":context,"offset":offset})
   }else{
    let uris=tracks.iter().skip(start).map(|t|t["uri"].as_str().filter(|u|track_uri(u))
        .ok_or("This visible list includes an item that cannot play on a Spotify device.")).collect::<Result<Vec<_>,_>>()?;
    if uris.len()>100{return Err("This context cannot be sent as a complete remote queue. Open the original album or playlist instead.".into());}
    json!({"uris":uris})
   };
   if let Some(ms)=start_position(input,selected_track)?{body["position_ms"]=json!(ms);}
   command(target,"play","",false,body)},
  "queue_add"=>{if r.add_queue{return blocked();}let uri=valid_track(input)?;command(target,"queue",&format!("uri={uri}"),true,json!({}))},
  "play_upcoming"=>return Err("Choose Next on the active device; remote queue jumping is unavailable.".into()),
  _=>return Err("This feature needs local playback. Transfer to this iPhone first.".into())
 }; Ok(Some(out))
}
pub(super) fn confirmed_transfer(state:&ConnectState,target:&str)->bool{
 state.connected&&state.cluster.as_ref().is_some_and(|c|c.active_device_id==target&&c.active().is_some_and(|d|!d.is_offline))
}
/// A device becoming active isn't by itself proof that our local engine has
/// accepted the playback. For a handoff to our phone wait for the matching
/// track and the expected playing/paused status, without starting anything
/// here or fetching media to verify it.
pub(super) fn local_handoff_ready(state:&ConnectState, local:&PlayerState)->bool{
 let Some(c)=state.cluster.as_ref()else{return false;};
 if !confirmed_transfer(state,&state.local_id){return false;}
 let p=&c.player;
 if p.track.uri.is_empty(){return false;}
 let matching=local.now_playing.as_ref().is_some_and(|t|t.uri==p.track.uri);
 let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
 let position=if p.is_paused{p.position_ms.max(0) as u64}else{p.position_at(now)};
 let tolerance=if p.is_paused{1_200}else{4_000};
 let context_matches=p.context_uri.is_empty()||local.context_uri==p.context_uri;
 matching && context_matches && local.position_ms.abs_diff(position)<=tolerance &&
 local.error.is_none() && !local.audio_loading && if p.is_paused {local.paused} else {local.is_playing()}
}

#[cfg(test)]
mod local_handoff_tests {
 use super::*;
 use rustify_connect::{ClusterView,DeviceView,RemotePlayerView};
 #[test]
 fn local_target_is_not_ready_until_local_playback_matches(){
  let uri="spotify:track:0000000000000000000001";
  let state=ConnectState{connected:true,local_id:"phone-fixture".into(),cluster:Some(ClusterView{
   active_device_id:"phone-fixture".into(),devices:vec![DeviceView{id:"phone-fixture".into(),..Default::default()}],
   player:RemotePlayerView{track:RemoteTrackView{uri:uri.into(),..Default::default()},is_paused:true,..Default::default()},
   ..Default::default()}),..Default::default()};
  assert!(confirmed_transfer(&state,"phone-fixture"));
  assert!(!local_handoff_ready(&state,&PlayerState::default()));
  let local=PlayerState{now_playing:Some(Track{uri:uri.into(),..Default::default()}),paused:true,..Default::default()};
  assert!(local_handoff_ready(&state,&local));
 }
}
