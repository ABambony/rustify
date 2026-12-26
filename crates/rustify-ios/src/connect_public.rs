//! Read-only public Spotify Web API metadata adapter. This does not register
//! a native device, decode music, or use a second transport for blocked writes.
use crate::connect_controller::device_id_valid;
use rustify_connect::{ClusterView,ConnectState,DeviceKind,DeviceView,RemotePlayerView,RemoteRestrictions,RemoteTrackView};
use serde_json::{Value,json};
use std::time::{Duration,Instant};

pub(super) const PLAYER:&str="https://api.spotify.com/v1/me/player?additional_types=track,episode";
pub(super) const DEVICES:&str="https://api.spotify.com/v1/me/player/devices";
pub(super) const QUEUE:&str="https://api.spotify.com/v1/me/player/queue";
fn now_ms()->u64{std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64}
/// A live dealer/socket is registration, not a perpetual authority over an
/// old cluster. Regular native polls are 3s/15s; allow room for jitter.
pub(super) fn native_current(native:&ConnectState)->bool{
    let now=now_ms();
    native.connected&&native.cluster.as_ref().is_some_and(|c|
        c.received_ms>0&&c.received_ms<=now.saturating_add(5_000)&&now.saturating_sub(c.received_ms)<=45_000)
}
const FRESH_FOR:Duration=Duration::from_secs(35);
const INVENTORY_FOR:Duration=Duration::from_secs(60);
const QUEUE_FOR:Duration=Duration::from_secs(20);
const REFRESH_INTERVAL:Duration=Duration::from_secs(30);
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Refresh { Passive, Inventory, Queue, VisibleQueue, Confirmation }
impl Refresh {
    pub fn automatic(self)->bool { matches!(self,Self::Passive|Self::VisibleQueue) }
    pub fn quota_probe_eligible(self)->bool { matches!(self,Self::Inventory|Self::Queue) }
}
fn permission_denied(error:&str)->bool{error.contains("403")||error.contains("sign-in")}
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq)]
pub(super) struct Plan { pub player:bool,pub devices:bool,pub queue:bool }
impl Plan{pub fn any(self)->bool{self.player||self.devices||self.queue}}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct QueueKey{active:String,uri:String,playback:String,session:String,uid:String,observed_event:i64}
impl QueueKey{
    pub fn of(c:&ClusterView)->Self{
        let p=&c.player;Self{active:c.active_device_id.clone(),uri:p.track.uri.clone(),playback:p.playback_id.clone(),session:p.session_id.clone(),uid:p.track.uid.clone(),
            observed_event:if p.playback_id.is_empty()&&p.track.uid.is_empty(){c.changed_timestamp_ms}else{0}}
    }
}
#[derive(Default)]
pub(super) struct Cache{
    pub state:Option<ConnectState>,
    pub observed:Option<Instant>,
    pub last_attempt:Option<Instant>,
    pub refreshing:bool,
    pub error:Option<String>,
    pub preferred:Option<String>,
    pub inventory:Option<Value>,
    pub inventory_at:Option<Instant>,
    pub inventory_attempt:Option<Instant>,
    pub queue:Option<Value>,
    pub queue_key:Option<QueueKey>,
    pub queue_at:Option<Instant>,
    pub queue_attempt:Option<Instant>,
    queue_permission_denied:bool,
    pub state_error:bool,
    pub cancelled:std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Cache {
    pub fn fresh(&self)->bool{self.observed.is_some_and(|t|t.elapsed()<FRESH_FOR)}
    pub fn any_fresh(&self)->bool{self.fresh()||self.inventory_fresh()}
    fn inventory_fresh(&self)->bool{self.inventory_at.is_some_and(|t|t.elapsed()<INVENTORY_FOR)}
    fn queue_fresh(&self,c:&ClusterView)->bool{
        self.queue_at.is_some_and(|t|t.elapsed()<QUEUE_FOR)&&self.queue_key.as_ref()==Some(&QueueKey::of(c))&&self.queue.as_ref()
            .is_some_and(|q|q["currently_playing"]["uri"].as_str()==Some(c.player.track.uri.as_str()))
    }
    pub fn plan(&self,native:&ConnectState,reason:Refresh,probe:bool)->Plan{
        if self.refreshing{return Plan::default();}
        // An intentional quota probe is exactly one player GET. No inventory
        // or queue request is bundled with it, even after a successful probe.
        if probe{return if reason.quota_probe_eligible(){Plan{player:true,..Default::default()}}else{Plan::default()};}
        let native_cluster=native.cluster.as_ref().filter(|_|native_current(native));
        let player=match reason{
            Refresh::Passive|Refresh::VisibleQueue=>native_cluster.is_none()&&self.last_attempt.is_none_or(|t|t.elapsed()>=REFRESH_INTERVAL)
                &&!self.error.as_deref().is_some_and(permission_denied),
            Refresh::Inventory|Refresh::Queue=>native_cluster.is_none()&&!self.fresh()
                &&self.last_attempt.is_none_or(|t|t.elapsed()>=REFRESH_INTERVAL),
            Refresh::Confirmation=>true,
        };
        let devices=reason==Refresh::Inventory&&!self.inventory_fresh()&&self.inventory_attempt.is_none_or(|t|t.elapsed()>=REFRESH_INTERVAL);
        // Only an explicitly opened or currently visible queue requests queue
        // metadata, never the ordinary player observer or a quota probe.
        let queue=matches!(reason,Refresh::Queue|Refresh::VisibleQueue)
            &&(!reason.automatic()||(!self.queue_permission_denied&&!self.error.as_deref().is_some_and(permission_denied)))
            &&self.queue_attempt.is_none_or(|t|t.elapsed()>=QUEUE_FOR)&&(player||{
                let observed=merge(native,self);
                observed.connected&&observed.cluster.as_ref().is_some_and(|c|
                    !c.active_device_id.is_empty()&&c.active_device_id!=observed.local_id&&!c.player.track.uri.is_empty()
                    &&!native_cluster.is_some_and(|n|QueueKey::of(n)==QueueKey::of(c)&&!n.player.next.is_empty())
                    &&!self.queue_fresh(c))
            });
        Plan{player,devices,queue}
    }
    pub fn begin(&mut self,plan:Plan)->bool{
        if self.refreshing||!plan.any(){return false;}
        self.refreshing=true;
        let now=Instant::now();if plan.player{self.last_attempt=Some(now);}
        if plan.devices{self.inventory_attempt=Some(now);}
        if plan.queue{self.queue_attempt=Some(now);}
        true
    }
    pub fn complete(&mut self,result:Result<(),String>){
        self.refreshing=false;self.error=result.err();
    }
    pub fn record_player(&mut self,player:Option<&Value>,local_id:&str,now:u64){
        let empty=json!({"devices":[]});
        let inventory=self.inventory.as_ref().filter(|_|self.inventory_fresh()).unwrap_or(&empty);
        let s=observation(player,inventory,None,local_id,now);
        if s.cluster.as_ref().is_some_and(|c|!c.active_device_id.is_empty()){self.preferred=None;}
        self.state=Some(s);self.observed=Some(Instant::now());self.state_error=false;
    }
    pub fn record_inventory(&mut self,value:Value){self.inventory=Some(value);self.inventory_at=Some(Instant::now());}
    pub fn record_queue(&mut self,value:Option<Value>,key:QueueKey){self.queue=value;self.queue_key=Some(key);self.queue_at=Some(Instant::now());self.queue_permission_denied=false;}
    pub fn record_queue_failure(&mut self,error:&str){if permission_denied(error){self.queue_permission_denied=true;}}
    // A rapid sequence of queue mutations must not reset the automatic read budget.
    pub fn invalidate_queue(&mut self){self.queue=None;self.queue_key=None;self.queue_at=None;}
}
fn strval(v:&Value)->String{v.as_str().unwrap_or_default().to_owned()}
fn device(v:&Value,local_id:&str)->Option<DeviceView>{
 let id=v["id"].as_str().filter(|s|device_id_valid(s))?.to_owned();
 // The Web API's restriction bit is authoritative for its own mutations.
 // Missing restriction metadata is not a permission grant.
 let controllable=v["is_restricted"].as_bool()==Some(false);
 let volume=v["volume_percent"].as_u64().filter(|p|*p<=100);
 let supports=v["supports_volume"].as_bool()==Some(true)&&volume.is_some();
 let kind=match v["type"].as_str().unwrap_or("").to_ascii_lowercase().as_str(){
    "computer"=>DeviceKind::Computer,"smartphone"=>DeviceKind::Phone,"tablet"=>DeviceKind::Tablet,"speaker"=>DeviceKind::Speaker,"tv"=>DeviceKind::Tv,
    "avr"=>DeviceKind::Avr,"stb"=>DeviceKind::Stb,"audiodongle"=>DeviceKind::AudioDongle,"automobile"=>DeviceKind::Automobile,
    "gameconsole"=>DeviceKind::GameConsole,"castvideo"=>DeviceKind::CastVideo,"castaudio"=>DeviceKind::CastAudio,_=>DeviceKind::Unknown
 };
 Some(DeviceView{id:id.clone(),name:strval(&v["name"]),kind,volume_raw:volume.map(|p|((p as f64/100.)*65535.).round() as u32).unwrap_or(0),
    is_active:false,is_self:id==local_id,is_private_session:v["is_private_session"].as_bool().unwrap_or(false),
    can_play:true,can_be_controlled:controllable,can_transfer:controllable,disable_volume:!supports,..Default::default()})
}
fn track(v:&Value)->RemoteTrackView{
 let mut t=RemoteTrackView::default(); t.uri=strval(&v["uri"]);
 if t.uri.is_empty(){return t;}
 let title=strval(&v["name"]); let artists=v["artists"].as_array();
 let names=artists.map(|a|a.iter().filter_map(|x|x["name"].as_str()).collect::<Vec<_>>().join(", ")).filter(|s|!s.is_empty()).unwrap_or_else(||strval(&v["show"]["name"]));
 t.artist_uri=artists.and_then(|a|a.first()).map(|a|strval(&a["uri"])).unwrap_or_default();
 t.album_uri=strval(&v["album"]["uri"]);
 let image=v["album"]["images"].as_array().or_else(||v["images"].as_array()).and_then(|a|a.first()).map(|a|strval(&a["url"])).unwrap_or_default();
 for (k,s) in [("title",title),("artist_name",names),("album_title",strval(&v["album"]["name"])),("image_url",image),("duration",v["duration_ms"].as_u64().unwrap_or(0).to_string())]{
    if !s.is_empty(){t.metadata.insert(k.into(),s);}
 }
 t
}
pub(super) fn observation(player:Option<&Value>,devices:&Value,queue:Option<&Value>,local_id:&str,now_ms:u64)->ConnectState{
 let mut rows=devices["devices"].as_array().into_iter().flatten().filter_map(|v|device(v,local_id)).collect::<Vec<_>>();
 // The /devices list is availability, not proof of playback. A 204 current
 // state deliberately leaves active_device_id empty even if a list row says active.
 let active=player.and_then(|p|device(&p["device"],local_id)).filter(|_|player.is_some_and(|p|p["device"]["is_active"].as_bool()==Some(true)));
 let id=active.as_ref().map(|d|d.id.clone()).unwrap_or_default();
 if let Some(d)=active{
    rows.retain(|row|row.id!=d.id); rows.insert(0,d);
 }
 for d in &mut rows{d.is_active=d.id==id&&!id.is_empty();}
 let mut p=RemotePlayerView::default();
 let mut changed=0;
 if let Some(v)=player{
    changed=v["timestamp"].as_i64().unwrap_or_default();
    p.context_uri=strval(&v["context"]["uri"]);
    p.track=track(&v["item"]);
    // progress_ms is sampled by this response, while timestamp denotes the
    // last playback event, not where the returned progress was sampled.
    p.timestamp_ms=now_ms.min(i64::MAX as u64) as i64;
    p.position_ms=v["progress_ms"].as_i64().unwrap_or_default().max(0);
    p.duration_ms=v["item"]["duration_ms"].as_i64().unwrap_or_default().max(0);
    p.is_playing=v["is_playing"].as_bool().unwrap_or(false);
    p.is_paused=!p.is_playing; p.playback_speed=if p.track.uri.starts_with("spotify:episode:"){0.}else{1.};
    p.shuffle=v["shuffle_state"].as_bool().unwrap_or(false);
    p.repeat_context=v["repeat_state"]=="context";p.repeat_track=v["repeat_state"]=="track";
    let a=&v["actions"]["disallows"];let denied=|k:&str|a[k].as_bool().unwrap_or(false);
    p.restrictions=RemoteRestrictions{pause:denied("pausing"),resume:denied("resuming"),seek:denied("seeking"),
        skip_prev:denied("skipping_prev"),skip_next:denied("skipping_next"),shuffle:denied("toggling_shuffle"),
        repeat:denied("toggling_repeat_context")||denied("toggling_repeat_track"),add_queue:false,
        transfer:denied("transferring_playback"),remote_control:id.is_empty(),..Default::default()};
    // A queue response can lag the just-observed track. Never attach unrelated
    // queue metadata from a previous playback occurrence.
    if let Some(q)=queue.filter(|q|!p.track.uri.is_empty()&&q["currently_playing"]["uri"].as_str()==Some(&p.track.uri)){
        p.next=q["queue"].as_array().into_iter().flatten().map(track).filter(|t|!t.uri.is_empty()).take(100).collect();
    }
 }
 ConnectState{local_id:local_id.into(),enabled:true,connected:true,status:"Spotify Web API".into(),
   cluster:Some(ClusterView{active_device_id:id,devices:rows,player:p,changed_timestamp_ms:changed,
    server_timestamp_ms:now_ms.min(i64::MAX as u64) as i64,received_ms:now_ms,..Default::default()}),..Default::default()}
}

/// Resolve a temporarily missing receiver from a recent official observation.
/// A public 204 does not override an actually connected receiver. The public
/// state never makes the native iPhone receiver registered by itself.
pub(super) fn merge(receiver:&ConnectState,cache:&Cache)->ConnectState{
 let live_native=native_current(receiver);
 let fresh=cache.fresh()&&!cache.state_error;
 let mut out=receiver.clone();
 if receiver.connected&&!live_native{
    out.connected=false;
    out.status="Spotify Connect registered; waiting for current playback state.".into();
 }
 if let Some(public)=cache.state.as_ref(){
   let new_active=public.cluster.as_ref().zip(receiver.cluster.as_ref()).is_some_and(|(web,native)|
     !web.active_device_id.is_empty()&&web.changed_timestamp_ms>0&&web.changed_timestamp_ms>native.changed_timestamp_ms&&web.active_device_id!=native.active_device_id);
   if !live_native||(fresh&&new_active){
     let mut fallback=public.clone();
     if fallback.local_id.is_empty(){fallback.local_id=receiver.local_id.clone();}
     fallback.connected=fresh;
     if !fallback.connected{fallback.status="Spotify playback status is stale. Refresh devices.".into();}
     // Never let a stale public no-playback response erase known remote ownership.
     if fallback.connected||fallback.cluster.as_ref().is_some_and(|c|!c.active_device_id.is_empty())||receiver.cluster.is_none(){out=fallback;}
   }
 }
 let Some(cluster)=out.cluster.as_mut()else{return out;};
 // Device availability is independent of current playback. Official permissions
 // supplement known devices, but an inventory response alone never creates active state.
 if let Some(inventory)=cache.inventory.as_ref().filter(|_|cache.inventory_fresh()){
    let rows=inventory["devices"].as_array().into_iter().flatten().filter_map(|v|device(v,&out.local_id)).collect::<Vec<_>>();
    let active=cluster.active_device_id.clone();
    for d in &mut cluster.devices{
      if d.is_self{continue;}
      if let Some(w)=rows.iter().find(|w|w.id==d.id){d.can_be_controlled=w.can_be_controlled;d.can_transfer=d.can_transfer&&w.can_transfer;d.disable_volume=w.disable_volume;}
      else{d.can_be_controlled=false;d.can_transfer=false;}
    }
    for mut w in rows{if cluster.device(&w.id).is_none(){w.is_active=w.id==active&&!active.is_empty();cluster.devices.push(w);}}
 }
 let web=cache.state.as_ref().and_then(|s|s.cluster.as_ref()).filter(|_|fresh);
 if let Some(web)=web.filter(|w|w.active_device_id==cluster.active_device_id&&w.player.track.uri==cluster.player.track.uri){
   for (k,v) in &web.player.track.metadata{cluster.player.track.metadata.entry(k.clone()).or_insert_with(||v.clone());}
 }
 if cluster.player.next.is_empty()&&cache.queue_fresh(cluster){
    if let Some(q)=&cache.queue{cluster.player.next=q["queue"].as_array().into_iter().flatten().map(track).filter(|t|!t.uri.is_empty()).take(100).collect();}
 }
 out
}

#[cfg(test)]
mod tests{
 use super::*; use serde_json::json;
 #[test]
 fn public_204_or_nonmatching_queue_never_invents_a_target(){
  let devices=json!({"devices":[{"id":"desk","name":"Desk","is_active":true,"is_restricted":false,"supports_volume":true,"volume_percent":7},{"id":null}]});
  let s=observation(None,&devices,None,"phone",1000);
  let c=s.cluster.unwrap(); assert!(c.active_device_id.is_empty());assert_eq!(c.devices.len(),1);assert!(!c.devices[0].is_active);
 }
 #[test]
 fn public_metadata_position_and_limits_use_documented_fields(){
  let p=json!({"timestamp":5,"progress_ms":400,"is_playing":true,"item":{"uri":"spotify:track:0000000000000000000001","name":"Fixture","duration_ms":10000},
    "actions":{"disallows":{"seeking":true}},"device":{"id":"desk","is_active":true,"is_restricted":true,"supports_volume":false,"volume_percent":null}});
  let q=json!({"currently_playing":{"uri":"spotify:track:0000000000000000000002"},"queue":[{"uri":"spotify:track:0000000000000000000003"}]});
  let s=observation(Some(&p),&json!({"devices":[]}),Some(&q),"phone",1000);
  let c=s.cluster.unwrap(); assert_eq!(c.active_device_id,"desk"); assert_eq!(c.player.position_at(1500),900);assert!(c.player.restrictions.seek);
  assert!(!c.devices[0].can_be_controlled);assert!(c.devices[0].disable_volume);assert!(c.player.next.is_empty());
 }
 #[test]
 fn healthy_native_survives_public_no_playback_and_stale_fallback_is_not_live(){
  let p=json!({"timestamp":5,"progress_ms":100,"is_playing":false,"device":{"id":"desk","is_active":true,"is_restricted":false}});
  let native=observation(Some(&p),&json!({"devices":[]}),None,"phone",now_ms());
  let mut cache=Cache{state:Some(observation(None,&json!({"devices":[]}),None,"phone",30)),observed:Some(Instant::now()),..Default::default()};
  assert_eq!(merge(&native,&cache).cluster.unwrap().active_device_id,"desk");
  cache.state=Some(native.clone());cache.observed=Some(Instant::now()-Duration::from_secs(40));
  let mut offline=native;offline.connected=false;
  let last=merge(&offline,&cache);assert!(!last.connected);assert_eq!(last.cluster.unwrap().active_device_id,"desk");
 }
 #[test]
 fn plan_native_healthy_uses_inventory_once_never_eager_queue_or_player(){
   let mut n=observation(Some(&json!({"device":{"id":"desk","is_active":true,"is_restricted":false},"item":{"uri":"spotify:track:0000000000000000000001"}})),&json!({"devices":[]}),None,"phone",now_ms());
   let mut c=Cache::default();
   assert_eq!(c.plan(&n,Refresh::Passive,false),Plan::default());
   assert_eq!(c.plan(&n,Refresh::Inventory,false),Plan{devices:true,..Default::default()});
   c.record_inventory(json!({"devices":[]}));
   assert_eq!(c.plan(&n,Refresh::Inventory,false),Plan::default());
   assert_eq!(c.plan(&n,Refresh::Queue,false),Plan{queue:true,..Default::default()});
   n.cluster.as_mut().unwrap().player.next.push(RemoteTrackView::default());
   assert_eq!(c.plan(&n,Refresh::Queue,false),Plan::default());
   assert_eq!(c.plan(&n,Refresh::Inventory,true),Plan{player:true,..Default::default()});
 }
 #[test]
 fn plan_fallback_player_only_and_singleflight(){
   let n=ConnectState::default();let mut c=Cache::default();
   let p=c.plan(&n,Refresh::Passive,false);
   assert_eq!(p,Plan{player:true,..Default::default()});
   assert!(c.begin(p));
   for r in [Refresh::Passive,Refresh::Inventory,Refresh::Queue,Refresh::VisibleQueue,Refresh::Confirmation]{assert_eq!(c.plan(&n,r,false),Plan::default());}
   c.complete(Ok(()));
   assert_eq!(c.plan(&n,Refresh::Passive,false),Plan::default());
 }

 #[test]
 fn same_uri_new_occurrence_does_not_reuse_old_queue(){
   let uri="spotify:track:0000000000000000000001";
   let mut n=observation(Some(&json!({"timestamp":5,"device":{"id":"desk","is_active":true,"is_restricted":false},"item":{"uri":uri}})),&json!({"devices":[]}),None,"phone",now_ms());
   let mut c=Cache::default();let key=QueueKey::of(n.cluster.as_ref().unwrap());
   c.record_queue(Some(json!({"currently_playing":{"uri":uri},"queue":[{"uri":"spotify:track:0000000000000000000002"}]})),key);
   assert_eq!(merge(&n,&c).cluster.unwrap().player.next.len(),1);
   n.cluster.as_mut().unwrap().changed_timestamp_ms=6;
   assert!(merge(&n,&c).cluster.unwrap().player.next.is_empty());
 }

 #[test]
 fn visible_queue_refresh_is_lazy_bounded_and_never_a_quota_probe(){
   let uri="spotify:track:0000000000000000000001";
   let mut n=observation(Some(&json!({"timestamp":5,"device":{"id":"desk","is_active":true,"is_restricted":false},"item":{"uri":uri}})),&json!({"devices":[]}),None,"phone",now_ms());
   let mut c=Cache::default();
   let request=Plan{queue:true,..Default::default()};
   assert!(Refresh::VisibleQueue.automatic()&&!Refresh::VisibleQueue.quota_probe_eligible());
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,true),Plan::default());
   assert_eq!(c.plan(&n,Refresh::Passive,false),Plan::default());
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),request);
   assert!(c.begin(request));assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),Plan::default());
   let key=QueueKey::of(n.cluster.as_ref().unwrap());
   c.record_queue(Some(json!({"currently_playing":{"uri":uri},"queue":[{"uri":"spotify:track:0000000000000000000002"}]})),key.clone());
   c.complete(Ok(()));
   c.queue_attempt=Some(Instant::now()-QUEUE_FOR-Duration::from_secs(1));
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),Plan::default()); // queue is still fresh
   n.cluster.as_mut().unwrap().changed_timestamp_ms=6;
   assert!(merge(&n,&c).cluster.unwrap().player.next.is_empty());
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),request); // same URI, changed occurrence
   assert!(c.begin(request));c.complete(Ok(()));c.invalidate_queue();
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),Plan::default()); // append does not reset budget
   c.queue_attempt=Some(Instant::now()-QUEUE_FOR-Duration::from_secs(1));
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),request);
   c.record_queue(None,QueueKey::of(n.cluster.as_ref().unwrap())); // no usable queue response
   c.record_queue_failure("Spotify refused access (403)");
   c.complete(Ok(())); // unrelated successful state query must not clear the queue denial
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),Plan::default());
   assert_eq!(c.plan(&n,Refresh::Queue,false),request); // deliberate reopen may retry
 }
 #[test]
 fn visible_queue_expiry_does_not_replace_native_next(){
   let uri="spotify:track:0000000000000000000001";
   let mut n=observation(Some(&json!({"timestamp":5,"device":{"id":"desk","is_active":true,"is_restricted":false},"item":{"uri":uri}})),&json!({"devices":[]}),None,"phone",now_ms());
   let mut c=Cache::default();let key=QueueKey::of(n.cluster.as_ref().unwrap());
   let cached=json!({"currently_playing":{"uri":uri},"queue":[{"uri":"spotify:track:0000000000000000000002"}]});
   c.record_queue(Some(cached.clone()),key.clone());
   c.queue_at=Some(Instant::now()-QUEUE_FOR-Duration::from_secs(1));
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),Plan{queue:true,..Default::default()});
   c.record_queue(Some(cached),key);
   let native_uri="spotify:track:0000000000000000000003";
   n.cluster.as_mut().unwrap().player.next.push(track(&json!({"uri":native_uri})));
   assert_eq!(merge(&n,&c).cluster.unwrap().player.next[0].uri,native_uri);
   assert_eq!(c.plan(&n,Refresh::VisibleQueue,false),Plan::default());
 }

 #[test]
 fn registered_socket_with_old_cluster_is_not_current_authority(){
   let mut n=observation(Some(&json!({"device":{"id":"desk","is_active":true,"is_restricted":false}})),&json!({"devices":[]}),None,"phone",now_ms());
   assert!(native_current(&n));
   n.cluster.as_mut().unwrap().received_ms=now_ms().saturating_sub(46_000);
   assert!(!native_current(&n));
   let cache=Cache::default();let stale=merge(&n,&cache);
   assert!(!stale.connected);assert_eq!(stale.cluster.unwrap().active_device_id,"desk");
   assert_eq!(cache.plan(&n,Refresh::Passive,false),Plan{player:true,..Default::default()});
 }

}
