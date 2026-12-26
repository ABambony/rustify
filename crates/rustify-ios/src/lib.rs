//! C boundary for the native iOS app. All calls return a JSON envelope that Swift frees.

mod offline;
mod dj_gate;
mod mix;
mod connect_writes;
mod connect_controller;
mod connect_public;
#[cfg(test)]
mod connect_e2e_tests;

use rustify_core::catalog::{self, Card, Track};
use rustify_core::actions::{self, PlaylistPosition, RootlistPosition};
use rustify_core::login::{self, DevicePoll};
use rustify_core::dj;

use rustify_core::{ApiClient, AuthSession, Pathfinder, SpClient};
use rustify_player::{AbRepeat, AbRepeatAction, EqConfig, EqEffect, Player, PlayerCommand, RepeatMode, Spectrum, Transpose, MAX_TRANSPOSE};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::sync::{Arc, Mutex,RwLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH,Instant,Duration};

pub struct Bridge {
    runtime: tokio::runtime::Runtime,
    session: Mutex<Option<AuthSession>>,
    account_epoch:AtomicU64,
    lifecycle:RwLock<()>,
    login_generation:AtomicU64,
    pending_login:Mutex<Option<PendingLogin>>,
    approved_login:Mutex<Option<ApprovedLogin>>,
    cancelled_login_ids:Mutex<std::collections::VecDeque<String>>,
    session_offline:AtomicBool,
    player: Mutex<Option<Player>>,
    receiver: Mutex<Option<rustify_connect::Receiver>>,
    connect_writes: Arc<connect_writes::ConnectWrites>,
    public_connect: Mutex<Arc<Mutex<connect_public::Cache>>>,
    connect_foreground: AtomicBool,
    connect_enabled: AtomicBool,
    transfer_in_progress: AtomicBool,
    dj_cursor: Arc<Mutex<Option<(u64, dj::Cursor)>>>,
    dj_gate: Arc<dj_gate::DjGate>,
    dj_loading: Arc<AtomicBool>,
    dj_retry_after: Arc<AtomicU64>,
    downloads: offline::Downloads,
    mixer: mix::Mixer,
    spectrum: Mutex<SpectrumState>,
}

struct PendingLogin {id:String,generation:u64,code:Option<String>,expires:Option<Instant>}
#[derive(Clone)]
struct ApprovedLogin {
    id: String,
    generation: u64,
    previous_epoch: u64,
    epoch: u64,
    // Provider approval is only an in-memory candidate until accept.
    // None retains an exact-attempt tombstone after successful acceptance.
    credentials: Option<login::StoredSession>,
}
fn current_epoch_matches(epoch:u64,has_session:bool,input:&Value)->bool{
    input["account_epoch"].as_u64()==Some(epoch)||(epoch==0&&!has_session&&input.get("account_epoch").is_none())
}
fn login_attempt_id(input:&Value)->Result<&str,String>{
    input["attempt_id"].as_str().filter(|id|id.len()==36&&id.bytes().all(|c|c.is_ascii_hexdigit()||c==b'-'))
        .ok_or("Invalid login attempt".into())
}
/// Existing player staging must never open the old unscoped/pinned cache or
/// environment-provided path. Fresh app-temporary location, no account identifier.
fn isolated_player_cache()->Result<rustify_core::AudioCache,String>{
    static SERIAL:AtomicU64=AtomicU64::new(0);
    let unique=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    for _ in 0..8{
        let id=SERIAL.fetch_add(1,Ordering::Relaxed);
        let dir=std::env::temp_dir().join(format!("rustify-session-{}-{unique}-{id}",std::process::id()));
        match std::fs::create_dir(&dir){
            Ok(())=>return Ok(rustify_core::AudioCache::new(dir,512*1024*1024)),
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,
            Err(_)=>return Err("Cannot create a private temporary playback directory.".into()),
        }
    }
    Err("Cannot create a private temporary playback directory.".into())
}
fn signed_out_marker()->std::path::PathBuf{rustify_core::user_data::data_dir().join("session-signed-out")}
fn local_signout_marker()->bool{
    #[cfg(target_os="ios")]
    {signed_out_marker().exists()}
    #[cfg(not(target_os="ios"))]
    {true}
}
fn set_local_signout_marker(on:bool)->Result<(),String>{
    #[cfg(target_os="ios")]
    {
        let marker=signed_out_marker();
        if on{
            if let Some(parent)=marker.parent(){std::fs::create_dir_all(parent).map_err(|_|"Cannot save sign-out state.")?;}
            std::fs::write(marker,b"1").map_err(|_|"Cannot save sign-out state.".into())
        }else{
            match std::fs::remove_file(marker){Ok(())=>Ok(()),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),Err(_)=>Err("Cannot clear sign-out state.".into())}
        }
    }
    #[cfg(not(target_os="ios"))]
    {let _=on;Ok(())}
}

struct SpectrumState {
    reader: Spectrum,
    levels: [f32; 24],
}

impl Default for SpectrumState {
    fn default() -> Self { Self { reader: Spectrum::default(), levels: [0.; 24] } }
}

impl Bridge {
    fn start_receiver(&self, session: AuthSession, player: Player) {
        let _entered = self.runtime.enter();
        let receiver = rustify_connect::spawn(session, player,self.connect_enabled.load(Ordering::Acquire));
        *self.receiver.lock().unwrap_or_else(|e| e.into_inner()) = Some(receiver);
    }

    fn reset_public_cache(&self){
        let mut slot=self.public_connect.lock().unwrap_or_else(|e|e.into_inner());
        slot.lock().unwrap_or_else(|e|e.into_inner()).cancelled.store(true,Ordering::Release);
        *slot=Arc::new(Mutex::new(connect_public::Cache::default()));
    }

    fn stop_receiver(&self) {
        // Replace cache identity so an old session's in-flight query can
        // never republish its devices after sign-out or reconnect.
        self.reset_public_cache();
        if let Some(receiver) = self.receiver.lock().unwrap_or_else(|e| e.into_inner()).take() {
            receiver.close();
        }
    }

    fn session_result(&self)->Value{
        let session=self.session.lock().unwrap_or_else(|e|e.into_inner());
        let current=session.as_ref().filter(|s|!s.is_invalidated());
        json!({"authenticated":current.is_some(),"username":current.and_then(AuthSession::username),
            "account_epoch":self.account_epoch.load(Ordering::Acquire),"offline":current.is_some()&&self.session_offline.load(Ordering::Acquire)})
    }

    fn establish(&self,session:AuthSession,offline:bool)->Result<Value,String>{
        if !self.downloads.is_idle(){return Err("Previous session is still shutting down. Try again.".into());}
        let cache=isolated_player_cache()?;
        Ok(self.establish_prepared(session,offline,cache))
    }

    fn establish_prepared(&self,session:AuthSession,offline:bool,cache:rustify_core::AudioCache)->Value {
        let player=Player::spawn_with(session.clone(),cache);
        self.start_receiver(session.clone(),player.clone());
        // Publish account epoch and session identity under the same lock.
        {
            let mut current=self.session.lock().unwrap_or_else(|e|e.into_inner());
            *current=Some(session);
            *self.player.lock().unwrap_or_else(|e|e.into_inner())=Some(player);
            self.session_offline.store(offline,Ordering::Release);
            self.account_epoch.fetch_add(1,Ordering::AcqRel);
        }
        self.session_result()
    }

    fn load_approved_device(&self)->Result<(AuthSession,bool),String>{
        match self.runtime.block_on(AuthSession::from_stored_device()) {
            Ok(session)=>Ok((session,false)),
            Err(error) if !rustify_core::auth::login_rejected(&error)=>
                Ok((AuthSession::from_stored_offline().map_err(|_|error.to_string())?,true)),
            Err(error)=>Err(error.to_string()),
        }
    }

    fn restore(&self) -> Result<Value, String> {
        if self.session.lock().unwrap_or_else(|e|e.into_inner()).is_some(){return Ok(self.session_result());}
        // On non-iOS host tests/static-library use, never probe desktop Keychain/files.
        if local_signout_marker(){return Ok(self.session_result());}
        if !self.downloads.is_idle(){return Err("Previous session is still shutting down. Try again.".into());}
        if login::load_stored_session().is_none(){return Ok(self.session_result());}
        let (session,offline)=self.load_approved_device()?;
        self.establish(session,offline)
    }

    fn begin_login_attempt(&self,id:&str)->Result<u64,String>{
        // The cancellation check and generation publication share the same
        // ordering as early login_cancel (canceled IDs before pending state).
        // A delayed start for a canceled attempt must not supersede a newer one.
        let canceled=self.cancelled_login_ids.lock().unwrap_or_else(|e|e.into_inner());
        if canceled.iter().any(|x|x==id){return Err("Sign-in attempt canceled.".into());}
        let generation=self.login_generation.fetch_add(1,Ordering::AcqRel)+1;
        *self.approved_login.lock().unwrap_or_else(|e|e.into_inner())=None;
        *self.pending_login.lock().unwrap_or_else(|e|e.into_inner())=Some(PendingLogin{id:id.into(),generation,code:None,expires:None});
        drop(canceled);
        Ok(generation)
    }

    fn login_canceled(&self,id:&str,generation:u64)->bool{
        self.login_generation.load(Ordering::Acquire)!=generation||
            self.cancelled_login_ids.lock().unwrap_or_else(|e|e.into_inner()).iter().any(|x|x==id)
    }

    fn commit_login(&self,id:&str,generation:u64,credentials:login::StoredSession)->Result<Value,String>{
        if self.login_canceled(id,generation){return Err("Sign-in attempt canceled.".into());}
        if !self.downloads.is_idle(){return Err("Previous session is still shutting down. Try again.".into());}
        let cache=isolated_player_cache()?;
        let cache_dir=cache.dir().to_owned();
        // Disable restoration before persisting. Any failure or crash during
        // preparation leaves the sign-out marker in place.
        if let Err(error)=set_local_signout_marker(true){
            let _=std::fs::remove_dir(cache_dir);
            return Err(error);
        }
        let result:Result<Value,String>=(||{
            login::save_stored_session(&credentials).map_err(|e|e.to_string())?;
            let (session,offline)=self.load_approved_device()?;
            if self.login_canceled(id,generation){return Err("Sign-in attempt canceled.".into());}
            set_local_signout_marker(false)?;
            Ok(self.establish_prepared(session,offline,cache))
        })();
        match result{
            Ok(value)=>Ok(value),
            Err(error)=>{
                let _=std::fs::remove_dir(cache_dir);
                let marker=set_local_signout_marker(true);
                if login::logout().is_ok(){Err(error)}else if marker.is_ok(){
                    Err(format!("{error} Secure session removal is pending; retry sign-out."))
                }else{Err(format!("{error} Secure session removal and sign-out marker failed; retry sign-out before restarting."))}
            }
        }
    }

    fn logout_now(&self)->Result<Value,String>{
        let marker=set_local_signout_marker(true);
        if let Some(session)=self.session.lock().unwrap_or_else(|e|e.into_inner()).as_ref(){session.invalidate();}
        self.stop_receiver();
        self.dj_gate.invalidate();self.mixer.clear();
        let _=self.downloads.cancel_and_wait(Duration::from_secs(3));
        if let Some(player)=self.player.lock().unwrap_or_else(|e|e.into_inner()).take(){player.stop();}
        {
            let mut current=self.session.lock().unwrap_or_else(|e|e.into_inner());
            *current=None;
            self.session_offline.store(false,Ordering::Release);
            self.account_epoch.fetch_add(1,Ordering::AcqRel);
        }
        *self.dj_cursor.lock().unwrap_or_else(|e|e.into_inner())=None;
        *self.pending_login.lock().unwrap_or_else(|e|e.into_inner())=None;
        *self.approved_login.lock().unwrap_or_else(|e|e.into_inner())=None;
        #[cfg(target_os="ios")]
        let completed=login::logout().is_ok();
        #[cfg(not(target_os="ios"))]
        let completed=true;
        let mut result=self.session_result();result["logout_completed"]=json!(completed);
        if !completed{
            result["logout_warning"]=json!(if marker.is_ok(){"Signed out locally; secure session removal is pending. Retry sign out."}
                else{"Session removal and sign-out marker failed. Retry sign out before restarting the app."});
        }
        Ok(result)
    }

    fn session(&self) -> Result<AuthSession, String> {
        self.session.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .filter(|s|!s.is_invalidated()).cloned().ok_or_else(||"Sign in first".to_string())
    }

    fn player(&self) -> Result<Player, String> {
        self.player.lock().unwrap_or_else(|e| e.into_inner())
            .clone().ok_or_else(|| "Sign in first".to_string())
    }

    fn connect_snapshot(&self, for_command: bool) -> Result<rustify_connect::ConnectState, String> {
        if !self.connect_enabled.load(Ordering::Acquire){return Err("Spotify Connect is turned off.".into());}
        let remaining = self.receiver_retry();
        let state = self.receiver_state();
        // A throttled HTTP request does not invalidate data from a live dealer.
        if remaining > 0 && (for_command || !state.connected) {
            return Err(connect_writes::retry_message(remaining));
        }
        if !state.connected { return Err(state.status); }
        Ok(state)
    }

    fn native_receiver_state(&self) -> rustify_connect::ConnectState {
        self.receiver.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .map(|r|r.snapshot()).unwrap_or_default()
    }
    fn public_cache(&self)->Arc<Mutex<connect_public::Cache>>{
        self.public_connect.lock().unwrap_or_else(|e|e.into_inner()).clone()
    }
    fn receiver_state(&self) -> rustify_connect::ConnectState {
        if !self.connect_enabled.load(Ordering::Acquire){return rustify_connect::ConnectState{status:"Off".into(),..Default::default()};}
        let native=self.native_receiver_state();
        let cache=self.public_cache();
        let cache=cache.lock().unwrap_or_else(|e|e.into_inner());
        connect_public::merge(&native,&cache)
    }
    fn schedule_public_refresh(&self,reason:connect_public::Refresh) -> Result<(),String>{
        if !self.connect_enabled.load(Ordering::Acquire){return Ok(());}
        if reason.automatic()&&!self.connect_foreground.load(Ordering::Acquire){return Ok(());}
        let retry=self.receiver_retry().max(self.connect_writes.remaining());
        if retry>0{return Err(connect_writes::retry_message(retry));}
        let explicit=reason.quota_probe_eligible();
        let probe=self.connect_writes.quota_exceeded()&&self.connect_writes.quota_probe_allowed()&&explicit&&self.connect_writes.quota_probe_wait()==0;
        if self.connect_writes.held()&&!probe{return self.connect_writes.check();}
        let session=self.session()?;
        let native=self.native_receiver_state();
        let cache=self.public_cache();
        let cancelled=cache.lock().unwrap_or_else(|e|e.into_inner()).cancelled.clone();
        let plan={let mut c=cache.lock().unwrap_or_else(|e|e.into_inner());let p=c.plan(&native,reason,probe);if !c.begin(p){return Ok(());}p};
        let writes=self.connect_writes.clone();
        let handle=self.runtime.handle().clone();
        let local_id=native.local_id.clone();
        self.runtime.spawn_blocking(move||{
            let result=writes.run_refresh(probe,||{
                let api=ApiClient::from_session(&session);
                let fetch=|url:&str,probe:bool|handle.block_on(api.connect_player_query_controlled(url,probe,Some(&cancelled)))
                    .map_err(|(err,throttle)|(connect_api_error(&err),throttle));
                if plan.player{
                    let player=match fetch(connect_public::PLAYER,probe){Ok(p)=>p,Err(e)=>{cache.lock().unwrap_or_else(|e|e.into_inner()).state_error=true;return Err(e);}};
                    let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                    cache.lock().unwrap_or_else(|e|e.into_inner()).record_player(player.as_ref(),&local_id,now);
                }
                if plan.devices{
                    let devices=fetch(connect_public::DEVICES,false)?.unwrap_or_else(||json!({"devices":[]}));
                    cache.lock().unwrap_or_else(|e|e.into_inner()).record_inventory(devices);
                }
                if plan.queue{
                    let key={let c=cache.lock().unwrap_or_else(|e|e.into_inner());let s=connect_public::merge(&native,&c);
                        s.cluster.as_ref().filter(|v|s.connected&&!v.active_device_id.is_empty()&&v.active_device_id!=local_id)
                            .map(connect_public::QueueKey::of)};
                    if let Some(key)=key{
                        let queue=match fetch(connect_public::QUEUE,false){
                            Ok(q)=>q,Err(e)=>{cache.lock().unwrap_or_else(|e|e.into_inner()).record_queue_failure(&e.0);return Err(e);}
                        };
                        cache.lock().unwrap_or_else(|e|e.into_inner()).record_queue(queue,key);
                    }
                }
                Ok(())
            });
            cache.lock().unwrap_or_else(|e|e.into_inner()).complete(result);
        });
        Ok(())
    }

    fn receiver_retry(&self) -> u64 {
        self.receiver.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .map(|r|r.retry_after_seconds()).unwrap_or(0)
    }

    fn checked_remote_command(&self, target: &str, action: &str, input: &Value) -> Result<Value, String> {
        let result=self.connect_writes.run(|| {
            if self.transfer_in_progress.load(Ordering::Acquire) {
                return Err(("A Spotify device transfer is still being confirmed.".into(),None));
            }
            let state = self.connect_snapshot(true).map_err(|e| (e, None))?;
            let command = connect_controller::remote_command(&state, target, action, input)
                .map_err(|e|(e,None))?.ok_or(("Unsupported remote command".into(),None))?;
            let generation=state.cluster.as_ref().map(connect_controller::command_generation);
            let validate=||{
                if self.transfer_in_progress.load(Ordering::Acquire){return Err(interrupted_connect("A Spotify device transfer is still being confirmed.".into()));}
                let latest=self.connect_snapshot(true).map_err(interrupted_connect)?;
                if connect_controller::requires_same_occurrence(action)&&latest.cluster.as_ref().map(connect_controller::command_generation)!=generation{
                    return Err(interrupted_connect("Playback changed. Try the command again on the current track.".into()));
                }
                let current=connect_controller::remote_command(&latest,target,action,input).map_err(interrupted_connect)?;
                if current.as_ref()!=Some(&command){return Err(interrupted_connect("Playback changed. Try the command again on the current device.".into()));}
                Ok(())
            };
            let api=ApiClient::from_session(&self.session().map_err(|e|(e,None))?);
            self.runtime.block_on(api.connect_player_mutation_checked(command.post,&command.url,&command.body,Some(&validate)))
                .map_err(|(error,after)|(connect_api_error(&error),after))?;
            Ok(json!({}))
        });
        if result.is_ok()&&action=="queue_add"{self.public_cache().lock().unwrap_or_else(|e|e.into_inner()).invalidate_queue();}
        if (result.is_ok()&&!connect_public::native_current(&self.native_receiver_state()))||result.as_ref().err().is_some_and(|e|e.contains("(404)")){
            let _=self.schedule_public_refresh(connect_public::Refresh::Passive);
        }
        result
    }

    fn transfer_ready(&self,state:&rustify_connect::ConnectState,target:&str)->bool{
        if !connect_controller::confirmed_transfer(state,target){return false;}
        if target!=state.local_id{return true;}
        let native=self.native_receiver_state();
        connect_public::native_current(&native)&&connect_controller::confirmed_transfer(&native,target)&&
            self.player().is_ok_and(|player|connect_controller::local_handoff_ready(&native,&player.snapshot()))
    }

    fn transfer_confirmed(&self, target: &str) -> Result<Value,String> {
        if !connect_controller::device_id_valid(target) { return Err("Invalid Connect device ID".into()); }
        if self.transfer_in_progress.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_err() {
            return Err("A Spotify device transfer is still being confirmed.".into());
        }
        let _pending=PendingTransfer(&self.transfer_in_progress);
        let already=self.receiver_state();
        if self.transfer_ready(&already,target){return Ok(json!({}));}
        // Local ownership is not engine readiness. Never send a duplicate
        // transfer to a selected local target simply to wait for readiness.
        let already_owned=connect_controller::confirmed_transfer(&already,target);
        if !already_owned{self.connect_writes.check()?;}
        let source=already.cluster.as_ref().map(|c|c.active_device_id.clone()).unwrap_or_default();
        if source.is_empty(){
            let state=self.connect_snapshot(true)?;
            let cluster=state.cluster.as_ref().ok_or("Spotify Connect is synchronizing")?;
            if !cluster.active_device_id.is_empty(){return Err("Playback changed. Select the current device again.".into());}
            if cluster.device(target).is_none_or(|d|d.is_offline||!d.can_transfer){return Err("This device cannot accept playback.".into());}
            self.public_cache().lock().unwrap_or_else(|e|e.into_inner()).preferred=Some(target.into());
            return Ok(json!({}));
        }
        if !already_owned {self.connect_writes.run(|| {
            let state=self.connect_snapshot(true).map_err(|e|(e,None))?;
            let cluster=state.cluster.as_ref().ok_or(("Spotify Connect is synchronizing".into(),None))?;
            if connect_controller::confirmed_transfer(&state,target) { return Ok(()); }
            if source.is_empty() || source!=cluster.active_device_id {return Err(("There is no current playback to transfer, or the active device changed.".into(),None));}
            if cluster.player.restrictions.transfer || cluster.device(target).is_none_or(|d|d.is_offline||!d.can_transfer){
                return Err(("This Spotify device cannot accept playback.".into(),None));
            }
            let api=ApiClient::from_session(&self.session().map_err(|e|(e,None))?);
            // Spotify's default preserves whether the source was playing or paused.
            let validate=||{
                let latest=self.connect_snapshot(true).map_err(interrupted_connect)?;
                let cluster=latest.cluster.as_ref().ok_or_else(||interrupted_connect("Spotify Connect is synchronizing.".into()))?;
                if cluster.active_device_id!=source||cluster.player.restrictions.transfer||cluster.device(target).is_none_or(|d|d.is_offline||!d.can_transfer){
                    return Err(interrupted_connect("Playback or target changed before transfer. Select the current device again.".into()));
                }
                Ok(())
            };
            self.runtime.block_on(api.connect_player_mutation_checked(false,"https://api.spotify.com/v1/me/player",
                &json!({"device_ids":[target],"play":false}),Some(&validate))).map_err(|(e,a)|(connect_api_error(&e),a))
        })?;}
        // A successful HTTP mutation is only acceptance, not actual handoff.
        // Wait for the dealer or one explicit reconciliation request. No replay.
        let start=std::time::Instant::now();
        let mut refreshed=false;
        while start.elapsed() < std::time::Duration::from_secs(12) {
            let state=self.receiver_state();
            if self.transfer_ready(&state,target){
                self.public_cache().lock().unwrap_or_else(|e|e.into_inner()).preferred=None;
                return Ok(json!({}));
            }
            if self.connect_writes.quota_exceeded() {return Err("Transfer was requested but Spotify's quota is exhausted before confirmation.".into());}
            let retry=self.receiver_retry().max(self.connect_writes.remaining());
            if retry>0 {return Err(format!("Transfer has not been confirmed. {}",connect_writes::retry_message(retry)));}
            if state.connected && !refreshed && start.elapsed().as_secs()>=3 {
                // An explicit official status read can reconcile a lost push;
                // both transports' rate limits still block requests.
                let _=self.schedule_public_refresh(connect_public::Refresh::Confirmation);
                refreshed=true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let state=self.receiver_state();
        if target==state.local_id && connect_controller::confirmed_transfer(&state,target){
            return Err("Spotify selected this iPhone, but local playback is not ready yet. Check playback before trying again.".into());
        }
        Err("Transfer was requested, but Spotify has not confirmed the selected device. Check the current device before trying again.".into())
    }

    fn routed_transport(&self, action:&str,input:&Value)->Result<Option<Value>,String>{
        use connect_controller::{Target,select_target,local_media};
        if !connect_controller::routed(action){return Ok(None);}
        if self.transfer_in_progress.load(Ordering::Acquire) {return Err("A Spotify device transfer is still being confirmed.".into());}
        if action=="play_track" && input["track"]["uri"].as_str().is_some_and(local_media){return Ok(None);}
        if action=="play_context" && input["tracks"].as_array().and_then(|t|t.get(input["start"].as_u64().unwrap_or(0) as usize)).and_then(|t|t["uri"].as_str()).is_some_and(local_media){return Ok(None);}
        let player=self.player()?;
        let receiver=self.receiver_state();
        let target=select_target(&receiver,&player.snapshot());
        if receiver.cluster.as_ref().is_some_and(|c|c.active_device_id.is_empty())
            && matches!(action,"play_track"|"play_context"){
            let preferred=self.public_cache().lock().unwrap_or_else(|e|e.into_inner()).preferred.clone();
            if let Some(id)=preferred.filter(|id|id!=&receiver.local_id){
                return self.checked_remote_command(&id,action,input).map(Some);
            }
        }
        let expected=input.get("expected_device_id").and_then(Value::as_str);
        // If there is no verified target yet, catalog selection can start a new
        // local session, but an unowned transport command must not move anything.
        if receiver.cluster.is_none() && player.snapshot().now_playing.is_none()
            && !matches!(action,"play_track"|"play_context"|"dj_start"|"dj_request"|"dj_more") {
            return Err("No playback is available to control yet.".into());
        }
        match target{
            Target::Local=>{
                if expected.is_some_and(|id|!id.is_empty()){
                    return Err("Playback moved to this iPhone. Try the command again on the current device.".into());
                }
                Ok(None)
            },
            Target::Remote(id)=>{
                if expected.is_some_and(|e|e!=id){
                    return Err("Playback moved to another device. Try the command again on the current device.".into());
                }
                self.checked_remote_command(&id,action,input).map(Some)
            }
        }
    }

    fn connect_ui_command(&self,input:&Value)->Result<Value,String>{
        // A confirmed local engine command sends no HTTP; a remote 429 must
        // not prevent those controls. Remote mutations keep all existing holds.
        let target=required(input,"device_id")?;
        let observed=self.receiver_state();
        let local=target==observed.local_id&&connect_controller::confirmed_transfer(&observed,target);
        if !local{self.connect_writes.check()?;}
        if self.transfer_in_progress.load(Ordering::Acquire) {return Err("A Spotify device transfer is still being confirmed.".into());}
        if !connect_controller::device_id_valid(target){return Err("Invalid Connect device ID".into());}
        let command=required(input,"command")?;
        let state=self.connect_snapshot(false)?;
        if !connect_controller::confirmed_transfer(&state,target){return Err("Playback moved to another device.".into());}
        let mapped=match command{
            "play"|"pause"|"next"|"previous"=>json!({}),
            "seek"=>json!({"position_ms":input["value"]}),
            "volume"=>json!({"value":input["value"].as_f64().ok_or("Invalid volume")?/100.}),
            _=>return Err("Unknown Connect command".into())
        };
        if target==state.local_id {
            let native=self.native_receiver_state();
            if !connect_public::native_current(&native)||!connect_controller::confirmed_transfer(&native,target){
                return Err("Local playback is not confirmed yet.".into());
            }
            let player=self.player()?;
            match command {
                "play"|"pause"=>player.send(PlayerCommand::SetPaused(command=="pause")),
                "next"=>player.next(),
                "previous"=>player.previous(),
                "seek"=>player.seek_ms(mapped["position_ms"].as_u64().ok_or("Invalid position")?.min(player.snapshot().duration_ms)),
                "volume"=>player.set_volume(mapped["value"].as_f64().filter(|n|(0.0..=1.0).contains(n)).ok_or("Invalid volume")? as f32),
                _=>return Err("Unknown Connect command".into())
            };
            Ok(json!({}))
        } else {
            self.checked_remote_command(target,command,&mapped)
        }
    }

    fn maybe_fill_dj(&self, player: &Player) {
        let Some(epoch) = self.dj_gate.idle_epoch() else { return; };
        let state = player.snapshot();
        if state.context_uri != dj::URI || state.upcoming.len() > 2 { return; }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        if now < self.dj_retry_after.load(Ordering::Relaxed) { return; }
        let Some(cursor) = self.dj_cursor.lock().unwrap_or_else(|e| e.into_inner())
            .as_ref().filter(|(revision,_)| *revision == state.context_revision)
            .map(|(_, cursor)| cursor.clone()) else { return; };
        if self.dj_loading.compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed).is_err() { return; }
        let Ok(session) = self.session() else {
            self.dj_loading.store(false, Ordering::Relaxed);
            return;
        };
        let cursor_slot = self.dj_cursor.clone();
        let loading = self.dj_loading.clone();
        let retry_after = self.dj_retry_after.clone();
        let gate = self.dj_gate.clone();
        let player = player.clone();
        let revision = state.context_revision;
        self.runtime.spawn(async move {
            let api = ApiClient::from_session(&session);
            match cursor.load(&api).await {
                Ok(page) => {
                    gate.if_idle(epoch, || {
                        let state = player.snapshot();
                        if state.context_uri == dj::URI && state.context_revision == revision {
                            let mut slot = cursor_slot.lock().unwrap_or_else(|e| e.into_inner());
                            if slot.as_ref().is_some_and(|(owner, _)| *owner == revision) {
                                *slot = page.next.map(|next| (revision, next));
                                player.send(PlayerCommand::AppendDj { revision, tracks: page.tracks });
                            }
                        }
                    });
                }
                Err(_) => {
                    gate.if_idle(epoch, || {
                        if player.snapshot().context_revision == revision {
                            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                            retry_after.store(now + 30, Ordering::Relaxed);
                        }
                    });
                }
            }
            loading.store(false, Ordering::Relaxed);
        });
    }

    fn epoch_valid(&self,input:&Value)->bool{
        let session=self.session.lock().unwrap_or_else(|e|e.into_inner());
        current_epoch_matches(self.account_epoch.load(Ordering::Acquire),session.is_some(),input)
    }
    fn approved_cancel_matches(&self,input:&Value)->bool{
        let Ok(id)=login_attempt_id(input)else{return false;};
        let epoch=self.account_epoch.load(Ordering::Acquire);
        self.approved_login.lock().unwrap_or_else(|e|e.into_inner()).as_ref().is_some_and(|a|
            a.id==id&&a.credentials.is_none()&&a.epoch==epoch&&input["account_epoch"].as_u64().is_some_and(|e|e==a.epoch||e==a.previous_epoch))
    }
    fn request(&self,action:&str,input:Value)->Result<Value,String>{
        // Epoch is captured by the Swift caller before dispatch. The lifecycle
        // lock prevents changing session identity between validation and use.
        let exact_cancel=action=="login_cancel"&&self.approved_cancel_matches(&input);
        if !self.epoch_valid(&input)&&!exact_cancel{return Err("Account changed. Discarded the previous session's request.".into());}
        if action=="logout"{
            // Validate the epoch again while holding account identity, before
            // early invalidation cancels queued HTTP for this account.
            let session=self.session.lock().unwrap_or_else(|e|e.into_inner());
            if !current_epoch_matches(self.account_epoch.load(Ordering::Acquire),session.is_some(),&input){
                return Err("Account changed. Discarded the previous session's request.".into());
            }
            self.login_generation.fetch_add(1,Ordering::AcqRel);
            if let Some(session)=session.as_ref(){session.invalidate();}
        }
        if action=="login_cancel"{
            let id=login_attempt_id(&input)?;
            {let mut canceled=self.cancelled_login_ids.lock().unwrap_or_else(|e|e.into_inner());
             if !canceled.iter().any(|x|x==id){canceled.push_back(id.into());if canceled.len()>16{canceled.pop_front();}}}
            let mut pending=self.pending_login.lock().unwrap_or_else(|e|e.into_inner());
            if pending.as_ref().is_some_and(|p|p.id==id){
                self.login_generation.fetch_add(1,Ordering::AcqRel);*pending=None;
            }
            // Exact committed cancellation reconciles under the lifecycle
            // writer; never invalidate an arbitrary session before that lock.
            drop(pending);
        }
        if matches!(action,"restore"|"login_start"|"login_poll"|"login_accept"|"login_cancel"|"logout"|"proxy_set"){
            let _write=self.lifecycle.write().unwrap_or_else(|e|e.into_inner());
            if !self.epoch_valid(&input)&&!(action=="login_cancel"&&self.approved_cancel_matches(&input)){
                return Err("Account changed. Discarded the previous session's request.".into());
            }
            self.request_inner(action,input)
        }else{
            let _read=self.lifecycle.read().unwrap_or_else(|e|e.into_inner());
            if !self.epoch_valid(&input){return Err("Account changed. Discarded the previous session's request.".into());}
            self.request_inner(action,input)
        }
    }
    fn request_inner(&self, action: &str, input: Value) -> Result<Value, String> {
        if matches!(action, "play_track" | "play_context" | "play_upcoming" | "logout" | "proxy_set" | "connect_transfer") {
            self.dj_gate.invalidate();
        }
        if matches!(action, "logout" | "proxy_set") { self.mixer.clear(); }
        if let Some(result)=self.routed_transport(action,&input)? {return Ok(result);}
        match action {
            "restore" => self.restore(),
            "session_status" => Ok(self.session_result()),
            "login_start" => {
                if !cfg!(target_os="ios"){return Err("Device sign-in is available only in the iOS app.".into());}
                // An invalidated but not yet torn-down account also occupies this slot.
                if self.session.lock().unwrap_or_else(|e|e.into_inner()).is_some(){return Err("Sign out before starting another login.".into());}
                if !self.downloads.is_idle(){return Err("Previous session is still shutting down. Try again.".into());}
                let id=login_attempt_id(&input)?.to_owned();
                let generation=self.begin_login_attempt(&id)?;
                let code=self.runtime.block_on(login::start_device_login(login::DEFAULT_SCOPES)).map_err(|e|e.to_string())?;
                if self.login_canceled(&id,generation){return Err("Sign-in attempt canceled.".into());}
                let mut pending=self.pending_login.lock().unwrap_or_else(|e|e.into_inner());
                let p=pending.as_mut().filter(|p|p.id==id&&p.generation==generation&&self.login_generation.load(Ordering::Acquire)==generation)
                    .ok_or("Sign-in attempt canceled.")?;
                p.code=Some(code.device_code.clone());p.expires=Some(Instant::now()+Duration::from_secs(code.expires_in.min(3600)));
                Ok(json!({"device_code":code.device_code,"user_code":code.user_code,"verification_uri":code.verification_uri,
                    "verification_uri_complete":code.verification_uri_complete,"expires_in":code.expires_in,"interval":code.interval,"attempt_id":id}))
            }
            "login_poll" => {
                if !cfg!(target_os="ios"){return Err("Device sign-in is available only in the iOS app.".into());}
                let id=login_attempt_id(&input)?.to_owned();let code=required(&input,"device_code")?;
                let generation={
                    let p=self.pending_login.lock().unwrap_or_else(|e|e.into_inner());
                    let Some(p)=p.as_ref().filter(|p|p.id==id&&p.code.as_deref()==Some(code)&&p.expires.is_some_and(|t|Instant::now()<t))else{
                        return Ok(json!({"status":"canceled","account_epoch":self.account_epoch.load(Ordering::Acquire)}));};
                    p.generation
                };
                let result=self.runtime.block_on(login::poll_device_token(code)).map_err(|e|e.to_string())?;
                let valid=!self.login_canceled(&id,generation)&&self.pending_login.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
                    .is_some_and(|p|p.id==id&&p.generation==generation&&p.expires.is_some_and(|t|Instant::now()<t));
                if !valid{return Ok(json!({"status":"canceled","account_epoch":self.account_epoch.load(Ordering::Acquire)}));}
                let reply=match result{
                    DevicePoll::Pending=>json!({"status":"pending"}),
                    DevicePoll::SlowDown=>json!({"status":"slow_down"}),
                    DevicePoll::Expired=>{*self.pending_login.lock().unwrap_or_else(|e|e.into_inner())=None;json!({"status":"expired"})},
                    DevicePoll::Denied=>{*self.pending_login.lock().unwrap_or_else(|e|e.into_inner())=None;json!({"status":"denied"})},
                    DevicePoll::Approved(session)=>{
                        let previous_epoch=self.account_epoch.load(Ordering::Acquire);
                        // Approval does not activate playback or store credentials.
                        *self.approved_login.lock().unwrap_or_else(|e|e.into_inner())=Some(ApprovedLogin{
                            id:id.clone(),generation,previous_epoch,epoch:previous_epoch.wrapping_add(1),credentials:Some(session)});
                        *self.pending_login.lock().unwrap_or_else(|e|e.into_inner())=None;
                        json!({"status":"approved","account_epoch":previous_epoch})
                    }
                };
                Ok(reply)
            }
            "login_accept" => {
                if !cfg!(target_os="ios"){return Err("Device sign-in is available only in the iOS app.".into());}
                let id=login_attempt_id(&input)?;
                if self.session.lock().unwrap_or_else(|e|e.into_inner()).is_some(){return Err("Sign-in attempt is no longer current.".into());}
                let (generation,credentials)={
                    let mut approved=self.approved_login.lock().unwrap_or_else(|e|e.into_inner());
                    let a=approved.as_mut().filter(|a|a.id==id&&a.previous_epoch==self.account_epoch.load(Ordering::Acquire))
                        .ok_or("Sign-in attempt is no longer current.")?;
                    let credentials=a.credentials.take().ok_or("Sign-in attempt is no longer current.")?;
                    (a.generation,credentials)
                };
                // Retain the exact attempt tombstone so a queued cancellation
                // carrying the previous epoch can undo only this acceptance.
                let result=self.commit_login(id,generation,credentials);
                if result.is_err(){*self.approved_login.lock().unwrap_or_else(|e|e.into_inner())=None;}
                result
            }
            "login_cancel" => {
                if self.approved_cancel_matches(&input){return self.logout_now();}
                let id=login_attempt_id(&input)?;
                let mut approved=self.approved_login.lock().unwrap_or_else(|e|e.into_inner());
                if approved.as_ref().is_some_and(|a|a.id==id&&a.credentials.is_some()){*approved=None;}
                drop(approved);
                // A UI must not mistake another account for this attempt.
                if self.session().is_ok(){return Err("Sign-in attempt is no longer current.".into());}
                Ok(self.session_result())
            }
            "logout" => self.logout_now(),
            "local_files" => Ok(json!({ "tracks": rustify_core::local_files::all_tracks() })),
            "offline_status" => {
                let _ = self.session()?;
                Ok(self.downloads.status())
            }
            "offline_cancel" => self.downloads.cancel(),
            "offline_start" | "offline_remove" | "offline_library" | "offline_detail" => {
                let _ = self.session()?;
                Err(offline::UNAVAILABLE.into())
            }
            "connect_refresh" | "connect_queue_refresh" => {
                let reason=if action=="connect_queue_refresh"{connect_public::Refresh::Queue}else{connect_public::Refresh::Inventory};
                let cache=self.public_cache();
                let was_busy=cache.lock().unwrap_or_else(|e|e.into_inner()).refreshing;
                self.schedule_public_refresh(reason)?;
                let start=std::time::Instant::now();
                while cache.lock().unwrap_or_else(|e|e.into_inner()).refreshing && start.elapsed().as_secs()<8{
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                if was_busy&&reason==connect_public::Refresh::Queue&&!cache.lock().unwrap_or_else(|e|e.into_inner()).refreshing{
                    self.schedule_public_refresh(reason)?;
                }
                // Public errors are shown separately from native receiver status.
                Ok(json!({}))
            }
            "connect_enabled" => {
                let enabled=input["enabled"].as_bool().ok_or("Expected enabled flag")?;
                if self.transfer_in_progress.load(Ordering::Acquire){return Err("Wait until the pending transfer finishes.".into());}
                save_connect_enabled(enabled)?;
                self.connect_enabled.store(enabled,Ordering::Release);
                self.reset_public_cache();
                if let Some(receiver)=self.receiver.lock().unwrap_or_else(|e|e.into_inner()).as_ref(){receiver.enable(enabled);}
                Ok(json!({}))
            }
            "connect_foreground" => {
                self.connect_foreground.store(input["visible"].as_bool().unwrap_or(false),Ordering::Release);
                Ok(json!({}))
            }
            "connect_devices" => {
                let state = self.connect_snapshot(false)?;
                let cluster = state.cluster.ok_or("Spotify Connect is synchronizing")?;
                Ok(json!({ "devices": cluster.devices.iter().filter(|d| !d.is_offline).map(|d| json!({
                    "id": d.id, "name": d.name, "type": d.kind.label(),
                    "is_active": d.is_active, "is_restricted": !d.can_be_controlled, "can_transfer": d.can_transfer,
                    "is_local": d.is_self, "supports_volume": d.can_be_controlled&&!d.disable_volume,
                })).collect::<Vec<_>>() }))
            }
            "connect_receiver_status" => {
                let write_retry = self.connect_writes.remaining();
                let cache=self.public_cache();
                let public=cache.lock().unwrap_or_else(|e|e.into_inner());
                let public_connected=public.any_fresh()&&public.error.is_none();
                let public_status=public.error.as_deref();
                let public_refreshing=public.refreshing;
                let preferred=public.preferred.as_deref();
                let receiver = self.receiver.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(receiver) = receiver.as_ref() {
                    let state = receiver.snapshot();
                    let remaining = write_retry.max(receiver.retry_after_seconds());
                    Ok(json!({ "enabled": self.connect_enabled.load(Ordering::Acquire), "connected": state.connected&&self.connect_enabled.load(Ordering::Acquire),
                        "retry_after_seconds": remaining, "quota_exceeded": self.connect_writes.quota_exceeded(),
                        "quota_probe_wait":self.connect_writes.quota_probe_wait(),"quota_probe_allowed":self.connect_writes.quota_probe_allowed(),"public_connected":public_connected,"public_status":public_status,
                        "public_refreshing":public_refreshing,"preferred_device_id":preferred,"status": state.status, "local_id": state.local_id }))
                } else {
                    Ok(json!({ "enabled": self.connect_enabled.load(Ordering::Acquire), "connected": false, "status": "Off",
                        "retry_after_seconds": write_retry, "quota_exceeded": self.connect_writes.quota_exceeded(),
                        "quota_probe_wait":self.connect_writes.quota_probe_wait(),"quota_probe_allowed":self.connect_writes.quota_probe_allowed(),"public_connected":public_connected,"public_status":public_status,
                        "public_refreshing":public_refreshing,"preferred_device_id":preferred,"local_id": "" }))
                }
            }
            "connect_state" => {
                let state = self.connect_snapshot(false)?;
                let cluster = state.cluster.as_ref().ok_or("Spotify Connect is synchronizing")?;
                if cluster.active_device_id.is_empty() { return Ok(json!({ "active": false })); }
                let device = cluster.active();
                let remote = &cluster.player;
                let pick = |keys: &[&str]| keys.iter().find_map(|key|
                    remote.track.metadata.get(*key).filter(|value| !value.is_empty()));
                let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                Ok(json!({
                    "active": true,
                    "device_id": cluster.active_device_id,
                    "device_name": device.map(|d| &d.name),
                    "is_local": cluster.active_device_id==state.local_id,
                    "is_playing": remote.is_active_playing(),
                    "controls_available": connect_controller::remote_controls_available(&state),
                    "supports_seek": !remote.restrictions.seek,
                    "supports_next": !remote.restrictions.skip_next,
                    "supports_previous": !remote.restrictions.skip_prev,
                    "supports_toggle": if remote.is_active_playing(){!remote.restrictions.pause}else{!remote.restrictions.resume},
                    "title": pick(&["title", "name", "track_name"]),
                    "artists": pick(&["artist_name", "artist_names", "artist"]),
                    "progress_ms": remote.position_at(now),
                    "duration_ms": remote.duration_ms.max(0),
                    "volume_percent": device.map(|d| (d.volume() * 100.).round() as u32),
                    "supports_volume": device.is_some_and(|d| d.can_be_controlled && !d.disable_volume),
                }))
            }
            "connect_command" => self.connect_ui_command(&input),
            "proxy_get" => Ok(json!(rustify_core::proxy::current())),
            "proxy_set" => {
                let settings: rustify_core::proxy::ProxySettings = serde_json::from_value(input)
                    .map_err(|e| e.to_string())?;
                if settings.mode.is_manual() && settings.url().is_none() {
                    return Err("Enter a valid proxy host and port".into());
                }
                let session=self.session.lock().unwrap_or_else(|e|e.into_inner()).clone();
                // Prepare fallible cache construction before changing settings
                // or dismantling the active engine.
                let replacement=session.as_ref().map(|_|isolated_player_cache()).transpose()?;
                if let Err(error)=rustify_core::proxy::set(settings){
                    if let Some(cache)=replacement.as_ref(){let _=std::fs::remove_dir(cache.dir());}
                    return Err(error.to_string());
                }
                self.downloads.cancel()?;
                self.stop_receiver();
                if let Some(player) = self.player.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    player.stop();
                }
                if let Some((session,cache))=session.zip(replacement) {
                    let player = Player::spawn_with(session.clone(),cache);
                    self.start_receiver(session, player.clone());
                    *self.player.lock().unwrap_or_else(|e| e.into_inner()) = Some(player);
                }
                *self.dj_cursor.lock().unwrap_or_else(|e| e.into_inner()) = None;
                Ok(json!({}))
            }
            "connect_transfer" => self.transfer_confirmed(required(&input,"device_id")?),
            "saved_status" => {
                let uris: Vec<String> = serde_json::from_value(input.get("uris").cloned().ok_or("Missing uris")?)
                    .map_err(|e| e.to_string())?;
                let api = ApiClient::from_session(&self.session()?);
                let items = self.runtime.block_on(actions::are_in_library(&api, &uris))
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "saved": items.into_iter().filter_map(|(uri, saved)| saved.then_some(uri)).collect::<Vec<_>>() }))
            }
            "library_save" | "library_remove" => {
                let uri = required(&input, "uri")?.to_string();
                let api = ApiClient::from_session(&self.session()?);
                let result = if action == "library_save" {
                    self.runtime.block_on(actions::add_to_library(&api, &[uri], None))
                } else {
                    self.runtime.block_on(actions::remove_from_library(&api, &[uri]))
                };
                result.map_err(|e| e.to_string())?;
                Ok(json!({}))
            }
            "playlist_create" => {
                let name = required(&input, "name")?;
                let session = self.session()?;
                let api = ApiClient::from_session(&session);
                let username = match session.username() {
                    Some(name) => name,
                    None => self.runtime.block_on(actions::load_profile(&api))
                        .map_err(|e| e.to_string())?.username,
                };
                let uri = self.runtime.block_on(actions::create_playlist(&api, &username, name, library_position(&input)?))
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "uri": uri }))
            }
            "playlist_add" => {
                let playlist = required(&input, "playlist_uri")?;
                let track = required(&input, "track_uri")?.to_string();
                let api = ApiClient::from_session(&self.session()?);
                self.runtime.block_on(actions::add_to_playlist(&api, playlist, &[track], PlaylistPosition::Bottom, None))
                    .map_err(|e| e.to_string())?;
                Ok(json!({}))
            }
            "playlist_remove_track" | "playlist_move_track" => {
                let playlist = required(&input, "playlist_uri")?;
                let uid = required(&input, "uid")?;
                if uid.trim().is_empty() { return Err("Playlist row identity is unavailable; refresh this playlist.".into()); }
                let api = ApiClient::from_session(&self.session()?);
                if action == "playlist_remove_track" {
                    self.runtime.block_on(actions::remove_from_playlist(&api, playlist, &[uid.to_string()]))
                        .map_err(|e| e.to_string())?;
                } else {
                    let anchor = required(&input, "anchor_uid")?;
                    if anchor.is_empty() || anchor == uid { return Err("Invalid playlist move".into()); }
                    let position = match required(&input, "position")? {
                        "before" => PlaylistPosition::BeforeUid(anchor.to_string()),
                        "after" => PlaylistPosition::AfterUid(anchor.to_string()),
                        _ => return Err("Invalid playlist move position".into()),
                    };
                    self.runtime.block_on(actions::move_playlist_items(&api, playlist, &[uid.to_string()], position))
                        .map_err(|e| e.to_string())?;
                }
                Ok(json!({}))
            }
            "library_pin" => {
                let uri = required(&input, "uri")?;
                let pin = input["pinned"].as_bool().ok_or("Missing pinned state")?;
                let api = ApiClient::from_session(&self.session()?);
                if pin { self.runtime.block_on(actions::pin_library_item(&api, uri)) }
                else { self.runtime.block_on(actions::unpin_library_item(&api, uri)) }
                    .map_err(|e| e.to_string())?;
                Ok(json!({}))
            }
            "library_folder_create" | "library_folder_rename" => {
                let name = required(&input, "name")?.trim();
                if name.is_empty() { return Err("A folder needs a name".into()); }
                let session = self.session()?;
                let api = ApiClient::from_session(&session);
                let username = session.username().ok_or("Account name unavailable")?;
                if action == "library_folder_create" {
                    let position = library_position(&input)?;
                    let uri = self.runtime.block_on(actions::create_folder(&api, &username, name, position))
                        .map_err(|e| e.to_string())?;
                    Ok(json!({ "uri": uri }))
                } else {
                    self.runtime.block_on(actions::rename_folder(&api, &username, required(&input, "uri")?, name))
                        .map_err(|e| e.to_string())?;
                    Ok(json!({}))
                }
            }
            "playlist_update" => {
                let playlist = required(&input, "uri")?;
                let name = input.get("name").and_then(Value::as_str);
                let description = input.get("description").and_then(Value::as_str);
                let api = ApiClient::from_session(&self.session()?);
                self.runtime.block_on(actions::update_playlist_metadata(&api, playlist,
                    actions::PlaylistMetadataUpdate {
                        name, description, clear_description: false,
                    }))
                    .map_err(|e| e.to_string())?;
                Ok(json!({}))
            }
            "playlist_public" | "playlist_delete" => {
                let uri = required(&input, "uri")?;
                let session = self.session()?;
                let api = ApiClient::from_session(&session);
                let username = match session.username() {
                    Some(name) => name,
                    None => self.runtime.block_on(actions::load_profile(&api))
                        .map_err(|e| e.to_string())?.username,
                };
                if action == "playlist_public" {
                    let public = input.get("public").and_then(Value::as_bool).ok_or("Missing public")?;
                    self.runtime.block_on(actions::set_playlist_public(&api, &username, uri, public))
                        .map_err(|e| e.to_string())?;
                } else {
                    self.runtime.block_on(actions::delete_playlist(&api, &username, uri))
                        .map_err(|e| e.to_string())?;
                }
                Ok(json!({}))
            }
            "follow_user" => {
                let uri = required(&input, "uri")?.to_string();
                let api = ApiClient::from_session(&self.session()?);
                let result = if input.get("follow").and_then(Value::as_bool).unwrap_or(true) {
                    self.runtime.block_on(actions::follow_users(&api, &[uri]))
                } else {
                    self.runtime.block_on(actions::unfollow_users(&api, &[uri]))
                };
                result.map_err(|e| e.to_string())?;
                Ok(json!({}))
            }
            "profile_edit_name" => {
                let name = required(&input, "name")?.trim();
                if name.is_empty() { return Err("Name cannot be empty".into()); }
                let session = self.session()?;
                let username = session.username().ok_or("Username unavailable")?;
                let api = ApiClient::from_session(&session);
                self.runtime.block_on(SpClient::new(api).edit_profile_name(&username, name))
                    .map_err(|e| e.to_string())?;
                Ok(json!({}))
            }
            "scan_local" => {
                let root = rustify_core::user_data::data_dir().join("local");
                let (files, missed) = rustify_core::local_files::scan_and_register(&[root])
                    .map_err(|e| e.to_string())?;
                if let Some(error) = missed { return Err(error.to_string()); }
                Ok(json!({ "tracks": files.into_iter().map(|file| file.as_track()).collect::<Vec<_>>() }))
            }
            "home" | "browse" | "genre" | "author" | "home_section" | "artist_shelf" | "search" | "search_next" | "library" | "liked_moods" | "liked_songs" | "playlist" | "album" |
            "artist" | "profile" | "credits" | "podcast" | "audiobook" | "episode" | "track" | "lyrics" | "canvas" => {
                let session = self.session()?;
                let api = ApiClient::from_session(&session);
                let pf = Pathfinder::new(api.clone());
                self.runtime.block_on(async {
                    match action {
                        "home" => {
                            let home = catalog::load_home(&pf, input.get("facet").and_then(Value::as_str).unwrap_or(""))
                                .await.map_err(|e| e.to_string())?;
                            Ok(json!({
                                "greeting": home.greeting,
                                "chips": home.chips.into_iter().map(|c| json!({ "id": c.id, "label": c.label })).collect::<Vec<_>>(),
                                "sections": home.sections.iter().map(section_value).collect::<Vec<_>>()
                            }))
                        }
                        "browse" => {
                            let cards = catalog::load_browse(&pf).await.map_err(|e| e.to_string())?;
                            Ok(json!({ "cards": cards.iter().map(browse_card_value).collect::<Vec<_>>() }))
                        }
                        "genre" | "author" => {
                            let uri = required(&input, "uri")?;
                            let page = if action == "author" { catalog::load_author(&SpClient::new(api.clone()), &pf, uri).await }
                                else { catalog::load_genre(&pf, uri).await }.map_err(|e| e.to_string())?;
                            Ok(genre_value(&page))
                        }
                        "home_section" => {
                            let section = catalog::load_home_section(&pf, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            Ok(section_value(&section))
                        }
                        "artist_shelf" => {
                            let shelf = match required(&input, "shelf")? {
                                "related" => catalog::ArtistShelf::Related,
                                "featuring" => catalog::ArtistShelf::Featuring,
                                "appears_on" => catalog::ArtistShelf::AppearsOn,
                                _ => return Err("Unknown artist shelf".into()),
                            };
                            let (name, cards) = catalog::load_artist_shelf(&pf, required(&input, "uri")?, shelf)
                                .await.map_err(|e| e.to_string())?;
                            Ok(json!({ "title": name, "subtitle": "", "cards": cards.iter().map(card_value).collect::<Vec<_>>() }))
                        }
                        "search" => {
                            let query = required(&input, "query")?;
                            let data = catalog::load_search(&pf, query).await.map_err(|e| e.to_string())?;
                            Ok(search_value(data))
                        }
                        "search_next" => {
                            let query = required(&input, "query")?;
                            let group = match required(&input, "group")? {
                                "tracks" => catalog::SearchGroup::Tracks,
                                "albums" => catalog::SearchGroup::Albums,
                                "artists" => catalog::SearchGroup::Artists,
                                "playlists" => catalog::SearchGroup::Playlists,
                                "profiles" => catalog::SearchGroup::Profiles,
                                "podcasts" => catalog::SearchGroup::Podcasts,
                                "audiobooks" => catalog::SearchGroup::Audiobooks,
                                "episodes" => catalog::SearchGroup::Episodes,
                                "authors" => catalog::SearchGroup::Authors,
                                _ => return Err("Invalid search group".into()),
                            };
                            let offset = input.get("offset").and_then(Value::as_u64).ok_or("Missing offset")?;
                            let data = catalog::load_search_page(&pf, query, group, offset)
                                .await.map_err(|e| e.to_string())?;
                            Ok(search_value(data))
                        }
                        "library" => {
                            let offset = input["offset"].as_u64().unwrap_or(0);
                            if offset >= 100_000 { return Err("Library page limit reached".into()); }
                            let folder = input["folder_uri"].as_str().filter(|v| !v.is_empty());
                            let raw = pf.web("libraryV3", json!({
                                "filters": null, "order": null, "textFilter": null,
                                "features": ["LIKED_SONGS", "YOUR_EPISODES_V2", "PRERELEASES", "PRERELEASES_V2", "EVENTS"],
                                "limit": 100, "offset": offset, "flatten": false, "expandedFolders": null,
                                "folderUri": folder, "includeFoldersWhenFlattening": true
                            })).await.map_err(|e| e.to_string())?;
                            library_page_value(&raw, session.username().as_deref(), offset)
                        }
                        "liked_moods" => {
                            let sp = SpClient::new(api.clone());
                            let uris: Vec<String> = serde_json::from_value(input["uris"].clone()).map_err(|e| e.to_string())?;
                            if uris.len() > 30_000 || uris.iter().any(|u| !u.starts_with("spotify:track:")) {
                                return Err("Invalid or oversized Liked Songs list".into());
                            }
                            let moods = sp.liked_moods().await.map_err(|e| e.to_string())?;
                            let mut matches = vec![Vec::<String>::new(); moods.len()];
                            if !moods.is_empty() {
                                let wanted = moods.iter().map(|m| m.wanted()).collect::<Vec<_>>();
                                for batch in uris.chunks(rustify_core::moods::TAG_BATCH) {
                                    let tags = sp.tags(batch).await.map_err(|e| e.to_string())?;
                                    for uri in batch {
                                        if let Some(tags) = tags.get(uri) {
                                            for (i, w) in wanted.iter().enumerate() {
                                                if w.fits(tags) { matches[i].push(uri.to_string()); }
                                            }
                                        }
                                    }
                                }
                            }
                            let mut seen = std::collections::HashSet::new();
                            Ok(json!({ "moods": moods.iter().zip(matches).filter(|(m, uris)| !uris.is_empty() && seen.insert(m.query.as_str()))
                                .map(|(m, uris)| json!({ "title": m.title, "query": m.query, "uris": uris })).collect::<Vec<_>>() }))
                        }
                        "liked_songs" | "playlist" => {
                            let sp = SpClient::new(api.clone());
                            let page = if action == "liked_songs" {
                                catalog::load_liked_songs_for(&sp, &api, session.username().as_deref()).await
                             } else { catalog::load_playlist_for(&sp, &api, required(&input, "uri")?, session.username().as_deref()).await }
                                .map_err(|e| e.to_string())?;
                            Ok(json!({ "uri": page.uri, "title": if action == "liked_songs" { "Liked Songs" } else { &page.title },
                                "subtitle": page.owner, "owner_id": page.owner_id, "description": page.description,
                                "art": page.art, "tracks": page.tracks, "uids": page.uids,
                                "total_tracks": page.total_tracks, "total_ms": page.total_ms, "made_for": page.made_for,
                                "virtual_kind": if page.uri == format!("spotify:playlist:{}",catalog::YOUR_EPISODES_PLAYLIST_ID) {Some("your_episodes")}
                                    else if matches!(page.uri.as_str(),catalog::COLLECTION_TRACKS_URI|catalog::LIKED_SONGS_URI) {Some("liked_songs")} else {None},
                                "public": page.public }))
                        }
                        "album" => {
                            let page = catalog::load_album(&pf, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            Ok(json!({ "uri": page.uri, "title": page.title, "subtitle": page.artist_names,
                                "art": page.art, "tracks": page.tracks }))
                        }
                        "artist" => {
                            let page = catalog::load_artist(&pf, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            Ok(json!({ "uri": page.uri, "title": page.name, "subtitle": page.bio,
                                "art": page.art, "tracks": page.top_tracks,
                                "albums": page.albums.iter().map(card_value).collect::<Vec<_>>(),
                                "singles": page.singles.iter().map(card_value).collect::<Vec<_>>(),
                                "popular": page.popular.iter().map(card_value).collect::<Vec<_>>(),
                                "featuring": page.featuring.iter().map(card_value).collect::<Vec<_>>(),
                                "related": page.related.iter().map(card_value).collect::<Vec<_>>(),
                                "appears_on": page.appears_on.iter().map(card_value).collect::<Vec<_>>() }))
                        }
                        "profile" => {
                            let profile = catalog::load_user_profile(&SpClient::new(api.clone()), required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            let visible_follows = profile.can_show_follows();
                            Ok(json!({ "uri": profile.uri, "username": profile.username,
                                "name": profile.display_name, "image": profile.image,
                                "followers": if visible_follows { profile.followers } else { 0 },
                                "following": if visible_follows { profile.following } else { 0 },
                                "is_following": profile.is_following, "is_current_user": profile.is_current_user,
                                "is_verified": profile.is_verified, "allow_follows": profile.allow_follows,
                                "show_follows": profile.show_follows,
                                "edit_name_disabled": profile.edit_name_disabled,
                                "bio": profile.bio, "location": profile.location, "pronouns": profile.pronouns,
                                "playlists": profile.public_playlists.iter().map(card_value).collect::<Vec<_>>(),
                                "total_public_playlists": profile.total_public_playlists,
                                "followers_list": if visible_follows { profile.followers_list.iter().map(card_value).collect::<Vec<_>>() } else { Vec::new() },
                                "following_list": if visible_follows { profile.following_list.iter().map(card_value).collect::<Vec<_>>() } else { Vec::new() },
                                "recent_artists": profile.recent_artists.iter().map(card_value).collect::<Vec<_>>(),
                                "top_artists": profile.top_artists.iter().map(card_value).collect::<Vec<_>>() }))
                        }
                        "credits" => {
                            let credits = catalog::load_track_credits(&pf, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            Ok(json!({ "groups": credits.groups.iter().map(|group| json!({
                                "name": group.name,
                                "people": group.people.iter().map(|person| json!({
                                    "name": person.name, "role": person.role, "uri": person.uri,
                                })).collect::<Vec<_>>()
                            })).collect::<Vec<_>>(), "sources": credits.sources }))
                        }
                        "podcast" | "audiobook" => {
                            let uri = required(&input, "uri")?;
                            let offset = input["offset"].as_u64().unwrap_or(0);
                            let page = if input["oldest"].as_bool() == Some(true) {
                                rustify_core::podcast::load_show_oldest(&pf, uri, offset, 50).await
                            } else { rustify_core::podcast::load_show(&pf, uri, offset, 50).await }
                                .map_err(|e| e.to_string())?;
                            Ok(json!({ "uri": page.show.uri, "title": page.show.name,
                                "subtitle": page.show.publisher, "art": page.show.art, "description": page.show.description,
                                "tracks": page.episodes.iter().map(|e| e.as_track()).collect::<Vec<_>>(),
                                "episodes": page.episodes.iter().map(episode_value).collect::<Vec<_>>(),
                                "total_tracks": page.total_episodes, "next_offset": page.next_offset,
                                "rating": page.show.rating.map(|(value, count)|json!({"value":value,"count":count})),
                                "topics": page.show.topics.iter().map(|(title,uri)|json!({"title":title,"uri":uri})).collect::<Vec<_>>(),
                                "trailer": page.show.trailer.as_deref().map(episode_value) }))
                        }
                        "episode" => {
                            let episode = rustify_core::podcast::load_episode(&pf, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            Ok(json!({ "uri": episode.uri, "title": episode.name,
                                "subtitle": episode.show_name, "art": episode.art, "description": episode.description,
                                "tracks": [episode.as_track()], "episodes": [episode_value(&episode)] }))
                        }
                        "track" => {
                            let track = catalog::load_track(&pf, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            Ok(json!({ "uri": track.uri, "title": track.title,
                                "subtitle": track.artist_names, "art": track.art,
                                "tracks": [track.clone()] }))
                        }
                        "lyrics" => {
                            let lyrics = rustify_core::lyrics::load_lyrics(&api, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            let text = lyrics.lines.iter().map(|line| line.words.clone()).collect::<Vec<_>>();
                            let (furigana, romanization) = rustify_core::readings::wanted(text.iter().map(String::as_str));
                            let readings = if furigana || romanization {
                                tokio::task::spawn_blocking(move || rustify_core::readings::read(&text))
                                    .await.map_err(|e| e.to_string())?
                            } else { vec![rustify_core::readings::LineReading::default(); lyrics.lines.len()] };
                            Ok(json!({ "provider": lyrics.provider_display_name, "sync_type": lyrics.sync_type, "is_rtl": lyrics.is_rtl,
                                "has_furigana": furigana, "has_romanization": romanization,
                                "lines": lyrics.lines.into_iter().zip(readings).map(|(line, reading)| json!({
                                    "start_ms": line.start_ms, "end_ms": line.end_ms,
                                    "words": line.words, "roman": reading.roman,
                                    "ruby": reading.ruby.into_iter().map(|part| json!({
                                        "start": part.start, "end": part.end, "text": part.text,
                                    })).collect::<Vec<_>>(),
                                    "syllables": line.syllables.into_iter().map(|part| json!({
                                        "start": part.start, "start_ms": part.start_ms,
                                        "end_ms": part.end_ms,
                                    })).collect::<Vec<_>>()
                                })).collect::<Vec<_>>() }))
                        }
                        "canvas" => {
                            let canvas = rustify_core::canvas::load_canvas(&pf, required(&input, "uri")?)
                                .await.map_err(|e| e.to_string())?;
                            Ok(match canvas {
                                Some(info) => json!({ "kind": info.kind, "url": info.url }),
                                None => json!({ "kind": "", "url": null }),
                            })
                        }
                        _ => unreachable!(),
                    }
                })
            }
            "player_state" => {
                let player=self.player()?;
                let state=player.snapshot();
                let native=self.native_receiver_state();
                let receiver=self.receiver_state();
                let remote_target=matches!(connect_controller::select_target(&receiver,&state),connect_controller::Target::Remote(_));
                if remote_target&&input["queue_visible"].as_bool().unwrap_or(false){
                    let _=self.schedule_public_refresh(connect_public::Refresh::VisibleQueue);
                }else if !connect_public::native_current(&native){
                    let _=self.schedule_public_refresh(connect_public::Refresh::Passive);
                }
                if remote_target {
                    let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                    if let Some(remote)=connect_controller::remote_snapshot(&receiver,now,state.auto_advance,
                        self.receiver_retry()>0 || self.connect_writes.held() || self.transfer_in_progress.load(Ordering::Acquire)) {return Ok(remote);}
                }
                self.maybe_fill_dj(&player);
                if let Ok(session) = self.session() {
                    self.mixer.maintain(&self.runtime, session, player.clone(), input["mix_whole_track"].as_bool().unwrap_or(false));
                }
                Ok(json!({
                    "track": state.now_playing,
                    "context_uri": state.context_uri,
                    "context_label": state.context_label,
                    "playing": state.is_playing(), "loading": state.audio_loading,
                    "transport_on": state.is_on(), "pace": state.pace, "speed": state.speed(),
                    "autoplay": state.autoplay, "format_label": state.format_label,
                    "sample_rate": state.sample_rate, "upcoming_revision": state.upcoming_revision,
                    "context_revision": state.context_revision, "context_index": state.context_index,
                    "upcoming_items": state.upcoming.iter().enumerate().map(|(index, item)| {
                        let (source, source_index) = queue_source(item.source);
                        json!({"index":index,"source":source,"source_index":source_index,"track":item.track})
                    }).collect::<Vec<_>>(),
                    "position_ms": state.position_ms, "duration_ms": state.duration_ms,
                    "playback_generation": state.playback_generation,
                    "finished_serial": state.finished_serial,
                    "mixing_from_uri": state.mixing_from.as_ref().map(|(uri, _)| uri),
                    "shuffle": state.shuffle,
                    "repeat": match state.repeat { RepeatMode::Off => "off", RepeatMode::Context => "context", RepeatMode::Track => "track" },
                    "error": state.error, "error_serial": state.error_serial,
                    "upcoming": state.upcoming.iter().map(|item| &item.track).collect::<Vec<_>>()
                    ,"volume": state.volume,
                    "ab_repeat": match state.ab_repeat {
                        AbRepeat::Off => "off", AbRepeat::Start(_) => "start", AbRepeat::Active { .. } => "active",
                    },
                    "ab_repeat_available": state.ab_repeat_available
                    ,"auto_advance": state.auto_advance
                    ,"dj_speaking": state.now_playing.as_ref().is_some_and(|track| track.narration.is_some())
                }))
            }
            "play_track" => {
                let track: Track = serde_json::from_value(input.get("track").cloned().ok_or("Missing track")?)
                    .map_err(|e| e.to_string())?;
                self.player()?.play_track(track);
                Ok(json!({}))
            }
            "play_context" => {
                let tracks: Vec<Track> = serde_json::from_value(input.get("tracks").cloned().ok_or("Missing tracks")?)
                    .map_err(|e| e.to_string())?;
                let label = required(&input, "label")?.to_string();
                let uri = required(&input, "uri")?.to_string();
                let start = input.get("start").and_then(Value::as_u64).unwrap_or(0) as usize;
                let selected = tracks.get(start).ok_or("Invalid starting track")?;
                if let Some(position_ms) = input.get("start_position_ms").and_then(Value::as_u64).filter(|p|*p > 0) {
                    if !selected.uri.starts_with("spotify:episode:") || position_ms >= selected.duration_ms {
                        return Err("Invalid episode resume position".into());
                    }
                    self.player()?.send(PlayerCommand::PlayContextAt { label, uri, tracks, start, position_ms });
                } else {
                    self.player()?.play_context(label, uri, tracks, start);
                }
                Ok(json!({}))
            }
            "mix_prepare" => {
                let accepted = self.mixer.prepare(self.player()?, required(&input, "uri")?.to_string(), &input)?;
                Ok(json!({"accepted": accepted}))
            }
            "mix_preview" | "mix_audition" => {
                let first: Track = serde_json::from_value(input.get("first").cloned().ok_or("Missing first track")?)
                    .map_err(|e| e.to_string())?;
                let second: Track = serde_json::from_value(input.get("second").cloned().ok_or("Missing second track")?)
                    .map_err(|e| e.to_string())?;
                let player = if action == "mix_audition" { Some(self.player()?) } else { None };
                mix::preview(&self.runtime, self.session()?, first, second, &input, player)
            }
            "mix_stop_preview" => {
                self.player()?.send(PlayerCommand::StopMixPreview);
                Ok(json!({}))
            }
            "toggle_pause" => { self.player()?.toggle_pause(); Ok(json!({})) }
            "pause_local" | "resume_local" => {
                let _=self.session()?;
                let player=self.player()?;
                let state=player.snapshot();
                let generation=input["expected_generation"].as_u64().ok_or("Missing playback generation")?;
                if state.now_playing.is_none()||generation!=state.playback_generation||self.transfer_in_progress.load(Ordering::Acquire)||
                    matches!(connect_controller::select_target(&self.receiver_state(),&state),connect_controller::Target::Remote(_)){
                    return Err("Local playback changed; ignored stale command.".into());
                }
                // Recheck the occurrence on the player thread, immediately
                // before admitting the idempotent command. Never send Spotify HTTP.
                let (reply,received)=std::sync::mpsc::channel();
                let timeout=Duration::from_secs(2);
                player.send(PlayerCommand::SetPausedForGeneration {generation,paused:action=="pause_local",deadline:Instant::now()+timeout,reply});
                received.recv_timeout(timeout).map_err(|_|"Local playback command was not confirmed.")??;
                Ok(json!({}))
            }
            "next" => { self.player()?.next(); Ok(json!({})) }
            "previous" => { self.player()?.previous(); Ok(json!({})) }
            "seek" => {
                let player = self.player()?;
                let position_ms = input.get("position_ms").and_then(Value::as_u64).ok_or("Missing position_ms")?;
                if let Some(generation) = input.get("expected_generation").and_then(Value::as_u64) {
                    let (reply, received) = std::sync::mpsc::channel();
                    let timeout = std::time::Duration::from_secs(2);
                    player.send(PlayerCommand::SeekForGeneration { generation, position_ms,
                        deadline: std::time::Instant::now() + timeout, reply });
                    received.recv_timeout(timeout).map_err(|_| "Seek has not been confirmed. Try again.".to_string())??;
                } else { player.seek_ms(position_ms); }
                Ok(json!({}))
            }
            "shuffle" => { self.player()?.toggle_shuffle(); Ok(json!({})) }
            "auto_advance" => {
                let enabled = input.get("enabled").and_then(Value::as_bool).ok_or("Missing enabled")?;
                self.player()?.set_auto_advance(enabled);
                Ok(json!({}))
            }
            "autoplay" => {
                let enabled = input.get("enabled").and_then(Value::as_bool).ok_or("Missing enabled")?;
                self.player()?.set_autoplay(enabled);
                Ok(json!({}))
            }
            "podcast_pace" => {
                let pace = input.get("pace").and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && (0.5..=3.).contains(v)).ok_or("Invalid episode speed")?;
                let player = self.player()?;
                if let Some(generation) = input.get("generation").and_then(Value::as_u64) {
                    let state = player.snapshot();
                    if state.playback_generation != generation ||
                        !state.now_playing.as_ref().is_some_and(|t| rustify_player::is_speech(t) && Some(t.uri.as_str()) == input.get("uri").and_then(Value::as_str)) ||
                        matches!(connect_controller::select_target(&self.receiver_state(),&state),connect_controller::Target::Remote(_)) {
                        return Err("Episode speed is available only on the current local episode.".into());
                    }
                    let (reply, received) = std::sync::mpsc::channel();
                    let timeout = std::time::Duration::from_secs(2);
                    let uri = required(&input, "uri")?.to_owned();
                    player.send(PlayerCommand::SetPaceForGeneration { generation, uri, pace: pace as f32,
                        deadline: std::time::Instant::now()+timeout, reply });
                    received.recv_timeout(timeout).map_err(|_| "Episode speed was not confirmed.".to_string())??;
                } else {
                    // Restoring a saved speech preference during sign-in does
                    // not change the speed of music.
                    player.send(PlayerCommand::SetPace(pace as f32));
                }
                Ok(json!({}))
            }
            "blocked_artists" => {
                let artists: Vec<String> = serde_json::from_value(input.get("uris").cloned().ok_or("Missing uris")?)
                    .map_err(|e| e.to_string())?;
                if artists.len() > 500 || artists.iter().any(|uri| !uri.starts_with("spotify:artist:")) {
                    return Err("Invalid blocked artists".into());
                }
                self.player()?.set_blocked_artists(artists);
                Ok(json!({}))
            }
            "repeat" => { self.player()?.cycle_repeat(); Ok(json!({})) }
            "volume" => {
                let volume = input.get("value").and_then(Value::as_f64).ok_or("Missing value")?;
                self.player()?.set_volume((volume as f32).clamp(0., 1.));
                Ok(json!({}))
            }
            "ab_repeat" => {
                let state = self.player()?.snapshot();
                let action = match required(&input, "action")? {
                    "start" => AbRepeatAction::SetStart,
                    "end" => AbRepeatAction::SetEnd,
                    "clear" => AbRepeatAction::Clear,
                    _ => return Err("Invalid A-B repeat action".into()),
                };
                self.player()?.send(PlayerCommand::SetAbRepeat { generation: state.playback_generation, action });
                Ok(json!({}))
            }
            "queue_next" | "queue_add" => {
                let track: Track = serde_json::from_value(input.get("track").cloned().ok_or("Missing track")?)
                    .map_err(|e| e.to_string())?;
                if action == "queue_next" { self.player()?.play_next(track) }
                else { self.player()?.add_to_queue(track) }
                Ok(json!({}))
            }
            "queue_move" => {
                let from = queue_guard(input.get("from_guard").ok_or("Missing queue row identity")?)?;
                let to = queue_guard(input.get("to_guard").ok_or("Missing queue destination identity")?)?;
                guarded_queue_command(&self.player()?, from, Some(to))?;
                Ok(json!({}))
            }
            "dj_auto_skip" => {
                let enabled = input.get("enabled").and_then(Value::as_bool).ok_or("Missing enabled")?;
                self.player()?.send(PlayerCommand::SkipDjSpeech(enabled));
                Ok(json!({}))
            }
            "dj_skip_voice" => {
                let player = self.player()?;
                if player.snapshot().now_playing.as_ref().is_some_and(|track| track.narration.is_some()) {
                    player.next();
                }
                Ok(json!({}))
            }
            "equalizer" => {
                let enabled = input.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                let values = input.get("gains").and_then(Value::as_array).ok_or("Missing gains")?;
                let gains: [f32; rustify_player::EQ_BANDS] = values.iter()
                    .map(|v| v.as_f64().map(|n| n as f32).ok_or("Invalid gain"))
                    .collect::<Result<Vec<_>, _>>()?.try_into().map_err(|_| "Invalid band count")?;
                self.player()?.set_equalizer(enabled, gains);
                Ok(json!({}))
            }
            "equalizer_pro" => {
                let values = input.get("gains").and_then(Value::as_array).ok_or("Missing gains")?;
                let gains: [f32; 12] = values.iter()
                    .map(|v| v.as_f64().map(|n| n as f32).ok_or("Invalid gain"))
                    .collect::<Result<Vec<_>, _>>()?.try_into().map_err(|_| "Expected 12 EQ bands")?;
                let effect = input.get("effect").and_then(Value::as_u64).unwrap_or(0) as usize;
                if effect >= EqEffect::ALL.len() { return Err("Invalid EQ effect".into()); }
                let preamp = input.get("preamp").filter(|v| !v.is_null())
                    .map(|v| v.as_f64().map(|n| n as f32).ok_or("Invalid preamp"))
                    .transpose()?;
                self.player()?.equalizer().configure(EqConfig {
                    enabled: input.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                    gains, preamp, effect: EqEffect::from_index(effect),
                });
                Ok(json!({}))
            }
            // Filter coefficients/rate from the *local* DSP; this does not alter playback.
            "equalizer_graph" => {
                let rate = self.player()?.equalizer().sample_rate();
                let mut graph = json!({
                    "sample_rate": rate,
                    "center_hz": rustify_player::PRO_FREQ,
                    "basic_indices": rustify_player::BASIC,
                    "q": rustify_player::EQ_FILTER_Q,
                    "gain_limit_db": rustify_player::EQ_MAX_DB,
                });
                // Optional reference for verification and future inspectors.
                // This is an analytical filter response, before preamp/effects,
                // not a measurement of the acoustic path.
                if let Some(values) = input.get("gains").and_then(Value::as_array) {
                    let gains: [f32; 12] = values.iter()
                        .map(|v| v.as_f64().map(|n| n as f32).ok_or("Invalid gain"))
                        .collect::<Result<Vec<_>, _>>()?.try_into().map_err(|_| "Expected 12 EQ bands")?;
                    let preamp = input.get("preamp").filter(|v| !v.is_null())
                        .map(|v| v.as_f64().map(|n| n as f32).ok_or("Invalid preamp"))
                        .transpose()?;
                    let enabled = input.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                    let mut cfg = EqConfig { enabled, gains, preamp, effect: EqEffect::None };
                    let headroom = if enabled { cfg.preamp_db(rate as f32) } else { 0.0 };
                    let frequencies: [f32; 129] = std::array::from_fn(|i| {
                        30. * (15_000_f32 / 30.).powf(i as f32 / 128.)
                    });
                    let mut response = [0.0; 129];
                    if enabled {
                        cfg.preamp = Some(0.);
                        cfg.response_db(rate as f32, &frequencies, &mut response);
                    }
                    graph["frequencies"] = json!(frequencies.to_vec());
                    graph["response_db"] = json!(response.to_vec());
                    graph["headroom_db"] = json!(headroom);
                }
                Ok(graph)
            }
            "spectrum" => {
                let player = self.player()?;
                let mut state = self.spectrum.lock().unwrap_or_else(|e| e.into_inner());
                let edges: [f32; 25] = std::array::from_fn(|index| {
                    30. * (15_000_f32 / 30.).powf(index as f32 / 24.)
                });
                let SpectrumState { reader, levels } = &mut *state;
                reader.read(player.equalizer(), &edges, levels);
                Ok(json!({ "levels": levels.to_vec() }))
            }
            "transpose" => {
                let settings: Transpose = serde_json::from_value(input)
                    .map_err(|e| e.to_string())?;
                if i16::from(settings.all).abs() > i16::from(MAX_TRANSPOSE) || settings.songs.iter().any(|(uri, shift)| {
                    !Transpose::moves(uri) || i16::from(*shift).abs() > i16::from(MAX_TRANSPOSE)
                }) { return Err("Invalid transpose settings".into()); }
                self.player()?.set_transpose(settings);
                Ok(json!({}))
            }
            "track_tempo" => {
                let uri = required(&input, "uri")?.to_string();
                let api = ApiClient::from_session(&self.session()?);
                let data = self.runtime.block_on(SpClient::new(api).tempos(&[uri.clone()]))
                    .map_err(|e| e.to_string())?;
                let tempo = data.get(&uri);
                Ok(json!({ "bpm": tempo.map(|t| t.bpm), "key": tempo.map(|t| t.key.as_str()) }))
            }
            "audio_quality" => {
                let index = input.get("index").and_then(Value::as_u64).ok_or("Missing index")?;
                if index >= rustify_core::spclient::AudioQuality::ALL.len() as u64 {
                    return Err("Invalid audio quality".into());
                }
                rustify_core::spclient::set_audio_quality(
                    rustify_core::spclient::AudioQuality::from_index(index as usize));
                self.player()?.reload_audio();
                Ok(json!({}))
            }
            "reload_audio" => { self.player()?.reload_audio(); Ok(json!({})) }
            "dj_available" => {
                let api = ApiClient::from_session(&self.session()?);
                Ok(json!({ "available": self.runtime.block_on(dj::available(&api)) }))
            }
            "dj_cancel" => {
                self.dj_gate.cancel(required(&input,"request_id")?);
                Ok(json!({}))
            }
            "dj_start" | "dj_request" | "dj_more" => {
                let api = ApiClient::from_session(&self.session()?);
                let player = self.player()?;
                let revision = player.snapshot().context_revision;
                let request_id = input.get("request_id").and_then(Value::as_str).unwrap_or("legacy-dj").to_owned();
                let ticket = self.dj_gate.begin(request_id, input.get("request_serial").and_then(Value::as_u64))?;
                let epoch = ticket.epoch;
                // Begin first: an automatic page cannot advance this cursor
                // between our snapshot and the explicit continuation request.
                let cursor = if action == "dj_more" {
                    let state = player.snapshot();
                    let found = self.dj_cursor.lock().unwrap_or_else(|e| e.into_inner())
                        .as_ref().filter(|(owner,_)| *owner == revision && state.context_uri == dj::URI && state.context_revision == revision)
                        .map(|(_, cursor)| cursor.clone());
                    let Some(cursor) = found else {
                        self.dj_gate.complete(epoch, || ());
                        return Err("No more DJ tracks in the current set.".into());
                    };
                    Some(cursor)
                } else { None };
                let text = input.get("text").and_then(Value::as_str).unwrap_or("");
                let result = self.runtime.block_on(async {
                    let operation = async {
                        match action {
                            "dj_start" => dj::start(&api).await,
                            "dj_request" => dj::request(&api, "", text).await,
                            _ => cursor.expect("validated cursor").load(&api).await,
                        }
                    };
                    tokio::select! {
                        biased;
                        _ = ticket.cancel => Err("DJ request cancelled"),
                        page = operation => page,
                    }
                });
                self.dj_gate.complete(epoch, || {
                    let page = result.map_err(str::to_string)?;
                    let state = player.snapshot();
                    if state.context_revision != revision ||
                        (action == "dj_more" && state.context_uri != dj::URI) ||
                        matches!(connect_controller::select_target(&self.receiver_state(),&state),connect_controller::Target::Remote(_)) {
                        return Err("DJ request cancelled".into());
                    }
                    let owner = if action == "dj_more" {
                        player.send(PlayerCommand::AppendDj { revision, tracks: page.tracks });
                        revision
                    } else {
                        if !page.tracks.iter().any(Track::is_playable) { return Err("DJ returned no playable tracks.".into()); }
                        // Only a confirmed engine replacement can own the new
                        // continuation cursor. Before that new revision is
                        // published, older DJ playback cannot consume it.
                        let (reply, received) = std::sync::mpsc::channel();
                        let timeout = std::time::Duration::from_secs(2);
                        player.send(PlayerCommand::ReplaceDjContext { context_revision: revision,
                            tracks: page.tracks, deadline: std::time::Instant::now()+timeout, reply });
                        received.recv_timeout(timeout).map_err(|_| "DJ replacement was not confirmed.".to_string())??
                    };
                    *self.dj_cursor.lock().unwrap_or_else(|e| e.into_inner()) = page.next.map(|next| (owner, next));
                    self.dj_retry_after.store(0, Ordering::Relaxed);
                    Ok(json!({}))
                }).unwrap_or_else(|| Err("DJ request cancelled".into()))
            }
            "play_upcoming" => {
                let guard = queue_guard(input.get("item_guard").ok_or("Missing queue row identity")?)?;
                guarded_queue_command(&self.player()?, guard, None)?;
                Ok(json!({}))
            }
            _ => Err(format!("Unknown action: {action}")),
        }
    }
}

fn queue_source(source: rustify_player::UpcomingSource) -> (&'static str,usize) {
    use rustify_player::UpcomingSource::*;
    match source { UserQueue(i)=>("queue",i), Context(i)=>("context",i), Autoplay(i)=>("autoplay",i) }
}
fn queue_guard(v:&Value)->Result<rustify_player::UpcomingGuard,String>{
    use rustify_player::UpcomingSource::*;
    let integer=|name:&str|v.get(name).and_then(Value::as_u64).ok_or_else(||format!("Missing queue {name}"));
    let position=usize::try_from(integer("source_index")?).map_err(|_|"Invalid queue source index")?;
    let source=match required(v,"source")?{
        "queue"=>UserQueue(position),"context"=>Context(position),"autoplay"=>Autoplay(position),
        _=>return Err("Unknown queue source".into())
    };
    Ok(rustify_player::UpcomingGuard{
        generation:integer("generation")?,context_revision:integer("context_revision")?,
        upcoming_revision:integer("upcoming_revision")?,
        index:usize::try_from(integer("index")?).map_err(|_|"Invalid queue index")?,
        source, uri:required(v,"uri")?.to_owned()
    })
}
fn guarded_queue_command(player:&Player,from:rustify_player::UpcomingGuard,to:Option<rustify_player::UpcomingGuard>)->Result<(),String>{
    let (reply,received)=std::sync::mpsc::channel();
    let timeout = std::time::Duration::from_secs(2);
    player.send(PlayerCommand::GuardedUpcoming {from,to,deadline:std::time::Instant::now()+timeout,reply});
    received.recv_timeout(timeout)
        .map_err(|_|"Queue command has not been confirmed. Refresh the queue.".to_owned())?
}

fn load_connect_enabled()->bool{
    if !cfg!(target_os="ios"){return true;}
    std::fs::read_to_string(rustify_core::user_data::data_dir().join("connect-enabled")).map_or(true,|v|v.trim()!="0")
}
fn save_connect_enabled(enabled:bool)->Result<(),String>{
    if !cfg!(target_os="ios"){return Ok(());}
    let root=rustify_core::user_data::data_dir();std::fs::create_dir_all(&root).map_err(|e|e.to_string())?;
    let file=root.join("connect-enabled");let tmp=root.join("connect-enabled.tmp");
    std::fs::write(&tmp,if enabled{"1"}else{"0"}).and_then(|_|std::fs::rename(&tmp,&file)).map_err(|e|e.to_string())
}

fn interrupted_connect(message:String)->rustify_core::SpotifyError{
    rustify_core::SpotifyError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted,message))
}
fn connect_api_error(error:&rustify_core::SpotifyError)->String{
    match error{
        rustify_core::SpotifyError::Io(e) if e.kind()==std::io::ErrorKind::Interrupted=>e.to_string(),
        rustify_core::SpotifyError::Status{status:401,..}=>"Spotify sign-in expired or was refused. Sign in again.".into(),
        rustify_core::SpotifyError::Status{status:403,..}=>"Spotify refused access. Check Premium, authorized playback permissions and device support (403).".into(),
        rustify_core::SpotifyError::Status{status:404,..}=>"Spotify could not find an active playback device (404). Refresh devices.".into(),
        rustify_core::SpotifyError::Status{status,..}=>format!("Spotify request failed ({status})."),
        _=>"Could not reach Spotify. Connection may be interrupted; refresh devices before trying again.".into(),
    }
}

struct PendingTransfer<'a>(&'a AtomicBool);
impl Drop for PendingTransfer<'_> {
    fn drop(&mut self) { self.0.store(false,Ordering::Release); }
}

struct DjLoadingGuard<'a>(&'a AtomicBool);

impl Drop for DjLoadingGuard<'_> {
    fn drop(&mut self) { self.0.store(false, Ordering::Relaxed); }
}

fn required<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input.get(key).and_then(Value::as_str).ok_or_else(|| format!("Missing {key}"))
}

fn card_value(card: &Card) -> Value {
    let kind = if card.uri == catalog::COLLECTION_TRACKS_URI || card.uri == "spotify:collection" { "liked_songs".to_string() }
        else if card.uri.starts_with("spotify:genre:") || card.uri.starts_with("spotify:page:") || card.uri.starts_with("spotify:section:") || card.subtitle == "Genre" { "genre".to_string() }
        else if card.uri.starts_with("spotify:author:") || card.subtitle == "Author" { "author".to_string() }
        else if card.uri.starts_with("spotify:user:") { "profile".to_string() }
        else if card.uri.starts_with("spotify:show:") { "podcast".to_string() }
        else if card.uri.starts_with("spotify:episode:") { "episode".to_string() }
        else if card.uri.starts_with("spotify:audiobook:") { "audiobook".to_string() }
        else { format!("{:?}", card.kind).to_lowercase() };
    let uri = if card.uri == "spotify:collection:episodes" {
        format!("spotify:playlist:{}",catalog::YOUR_EPISODES_PLAYLIST_ID)
    } else if kind == "liked_songs" { catalog::COLLECTION_TRACKS_URI.to_string() } else { card.uri.clone() };
    json!({ "uri": uri, "kind": if card.uri == "spotify:collection:episodes" { "playlist".to_string() } else { kind },
        "title": card.title, "subtitle": card.subtitle, "art": card.art,
        "round": card.round, "track": card.track, "color": card.color })
}

fn library_position(input: &Value) -> Result<RootlistPosition, String> {
    match input["folder_uri"].as_str().filter(|s| !s.is_empty()) {
        Some(uri) if uri.starts_with("spotify:user:") && uri.contains(":folder:") =>
            Ok(RootlistPosition::AfterUri(uri.to_string())),
        Some(_) => Err("Invalid folder".into()),
        None => Ok(RootlistPosition::Top),
    }
}

fn library_page_value(raw: &Value, viewer: Option<&str>, offset: u64) -> Result<Value, String> {
    let library = raw.pointer("/data/me/libraryV3").ok_or("Library response unavailable")?;
    let raw_items = library["items"].as_array().ok_or("Library items unavailable")?;
    let total = library["totalCount"].as_u64().ok_or("Library total unavailable")?;
    let parsed = catalog::parse_library_v3_page(raw, viewer);
    let n = offset.checked_add(raw_items.len() as u64).ok_or("Invalid library cursor")?;
    if raw_items.is_empty() && offset < total { return Err("Library page is incomplete. Retry this page.".into()); }
    let next = (n < total).then_some(n);
    if next.is_some_and(|n| n >= 100_000) { return Err("Library was too large to list completely.".into()); }
    use catalog::LibraryKind::*;
    let items = parsed.items.iter().filter_map(|i| {
        let kind = match i.kind {
            LikedSongs => "liked_songs", YourEpisodes => "your_episodes", Playlist => "playlist",
            Artist => "artist", Album => "album", Show => "podcast", Audiobook => "audiobook",
            Episode => "episode", Folder => "library_folder", Other => return None,
        };
        let route_uri = if matches!(i.kind, YourEpisodes) { format!("spotify:playlist:{}",catalog::YOUR_EPISODES_PLAYLIST_ID) }
            else if matches!(i.kind,LikedSongs) {"spotify:collection:tracks".to_string()} else {i.uri.clone()};
        Some(json!({ "uri": i.uri, "route_uri": route_uri, "title": i.name, "subtitle": i.subtitle,
            "kind": kind, "art": i.art, "pinned": i.pinned, "count": i.count,
            "added_at": i.added_at, "played_at": i.played_at, "year": i.year }))
    }).collect::<Vec<_>>();
    Ok(json!({ "items": items, "total_count": parsed.total_count, "next_offset": next }))
}

fn section_value(section: &catalog::HomeSection) -> Value {
    json!({"title":section.title,"subtitle":section.subtitle,"uri":section.uri,"recent":section.recent,
        "total":section.total,"cut":section.cut,"cards":section.cards.iter().map(card_value).collect::<Vec<_>>()})
}

fn genre_value(page: &catalog::GenrePage) -> Value {
    json!({"title":page.title,"subtitle":page.subtitle,"about":page.about,"cut":page.cut,
        "shelves":page.sections.iter().map(|s|{
            let mut value = section_value(&s.shelf);
            value["tiles"] = json!(s.tiles.iter().map(browse_card_value).collect::<Vec<_>>());
            value["whole"] = json!(s.whole);
            value["related"] = json!(s.related);
            value
        }).collect::<Vec<_>>(),"more":[]})
}

#[cfg(test)]
mod catalog_bridge_tests {
    use super::*;

    #[test]
    fn typed_library_preserves_folder_and_distinct_kinds_and_raw_cursor() {
        let raw = json!({"data":{"me":{"libraryV3":{"totalCount":105,"items":[
            {"pinned":true,"item":{"_uri":"spotify:user:fixture:folder:01234567","data":{"__typename":"Folder","name":"Nested","playlistCount":2}}},
            {"item":{"_uri":"spotify:collection:episodes","data":{"__typename":"PseudoPlaylist","name":"Your Episodes","count":4}}},
            {"item":{"_uri":"spotify:album:fixtureAlbum","data":{"__typename":"Album","name":"One album","date":{"year":2024}}}},
            {"item":{"_uri":"spotify:artist:fixtureArtist","data":{"__typename":"Artist","profile":{"name":"One artist"}}}},
            {"item":{"_uri":"spotify:show:fixtureShow","data":{"__typename":"Show","name":"One show","publisher":{"name":"Fixture"}}}},
            {"item":{"_uri":"spotify:track:gone","data":{"__typename":"NotFound"}}}
        ]}}}});
        let result = library_page_value(&raw,Some("fixture"),95).unwrap();
        assert_eq!(result["next_offset"],101);
        let items = result["items"].as_array().unwrap();
        assert_eq!(items.len(),5);
        assert_eq!(items[0]["kind"],"library_folder");
        assert_eq!(items[0]["pinned"],true);
        assert_eq!(items[1]["route_uri"],format!("spotify:playlist:{}",catalog::YOUR_EPISODES_PLAYLIST_ID));
        assert_eq!(items[2]["kind"],"album");
        assert_eq!(items[2]["year"],2024);
        assert_eq!(items[3]["kind"],"artist");
        assert_eq!(items[4]["kind"],"podcast");
        assert!(library_page_value(&json!({"errors":[{"message":"not loaded"}]}),None,0).is_err());
        assert!(library_page_value(&json!({"data":{"me":{"libraryV3":{"items":[]}}}}),None,0).is_err());
        assert!(library_page_value(&json!({"data":{"me":{"libraryV3":{"totalCount":42,"items":[]}}}}),None,0).is_err());
        assert!(library_page_value(&json!({"data":{"me":{"libraryV3":{"totalCount":0,"items":[]}}}}),None,0).is_ok());
    }

    #[test]
    fn provider_shelf_identity_and_search_top_come_from_source_not_titles() {
        let card = |uri: &str| Card { uri:uri.into(), kind:catalog::EntityKind::Playlist,
            title:"Same title".into(),subtitle:"Fixture".into(),art:catalog::ImageSet::default(),
            color:Some(0x992255),round:false,track:None };
        let a = catalog::HomeSection { title:"Same title".into(),uri:"spotify:section:A".into(),
            total:8,cut:true,cards:vec![card("spotify:playlist:one")],..Default::default() };
        let b = catalog::HomeSection { title:"Same title".into(),uri:"spotify:section:B".into(),
            cards:vec![card("spotify:playlist:two")],..Default::default() };
        assert_ne!(section_value(&a)["uri"],section_value(&b)["uri"]);
        assert_eq!(section_value(&a)["total"],8);
        assert_eq!(section_value(&a)["cut"],true);
        let data = catalog::SearchData {query:"Fixture".into(),top:Some(catalog::TopResult::Card(card("spotify:playlist:actualTop"))),
            playlists:vec![card("spotify:playlist:first")],..Default::default()};
        let value = search_value(data);
        assert_eq!(value["top"]["uri"],"spotify:playlist:actualTop");
        assert_eq!(value["playlists"][0]["uri"],"spotify:playlist:first");
        assert_eq!(value["top"]["color"],0x992255);
        let mut author=card("spotify:author:actual");
        author.subtitle="Auteur".into();
        assert_eq!(card_value(&author)["kind"],"author");
    }

    #[test]
    fn folder_creation_position_is_nested_and_episode_status_contains_no_transcript_url() {
        assert!(matches!(library_position(&json!({"folder_uri":"spotify:user:fixture:folder:01234567"})).unwrap(),
            RootlistPosition::AfterUri(uri) if uri=="spotify:user:fixture:folder:01234567"));
        assert!(library_position(&json!({"folder_uri":"spotify:playlist:wrong"})).is_err());
        let episode=rustify_core::podcast::Episode{uri:"spotify:episode:fixture".into(),
            played_ms:34_000,duration_ms:90_000,transcript:Some("fixture:authorized-provider-reference".into()),..Default::default()};
        let value=episode_value(&episode);
        assert_eq!(value["played_ms"],34_000);
        assert_eq!(value["transcript_available"],true);
        assert!(value.get("transcript").is_none());
    }
}

fn episode_value(e: &rustify_core::podcast::Episode) -> Value {
    json!({"uri":e.uri,"title":e.name,"show_uri":e.show_uri,"description":e.description,
        "release_date":e.release_date,"played_ms":e.played_ms,"finished":e.finished,
        "duration_ms":e.duration_ms,"transcript_available":e.transcript.is_some(),"track":e.as_track()})
}

fn browse_card_value(card: &catalog::BrowseCard) -> Value {
    json!({ "uri": card.uri, "kind": "genre", "title": card.title,
        "subtitle": "", "art": card.art, "round": false, "track": null, "color": card.color })
}

fn search_value(data: catalog::SearchData) -> Value {
    let next: HashMap<&'static str, u64> = data.next.iter().map(|(group, offset)| {
        let name = match group {
            catalog::SearchGroup::Tracks => "tracks",
            catalog::SearchGroup::Albums => "albums",
            catalog::SearchGroup::Artists => "artists",
            catalog::SearchGroup::Playlists => "playlists",
            catalog::SearchGroup::Profiles => "profiles",
            catalog::SearchGroup::Podcasts => "podcasts",
            catalog::SearchGroup::Audiobooks => "audiobooks",
            catalog::SearchGroup::Episodes => "episodes",
            catalog::SearchGroup::Authors => "authors",
        };
        (name, *offset)
    }).collect();
    json!({
        "query": data.query, "next": next,
        "top": data.top.as_ref().map(|top| match top {
            catalog::TopResult::Card(card) => card_value(card),
            catalog::TopResult::Track(t) => json!({"uri":t.uri,"kind":"track","title":t.title,
                "subtitle":t.artist_names,"art":t.art,"round":false,"track":t,"color":t.color}),
        }),
        "tracks": data.tracks,
        "albums": data.albums.iter().map(card_value).collect::<Vec<_>>(),
        "artists": data.artists.iter().map(card_value).collect::<Vec<_>>(),
        "playlists": data.playlists.iter().map(card_value).collect::<Vec<_>>(),
        "profiles": data.profiles.iter().map(card_value).collect::<Vec<_>>(),
        "podcasts": data.podcasts.iter().map(card_value).collect::<Vec<_>>(),
        "audiobooks": data.audiobooks.iter().map(card_value).collect::<Vec<_>>(),
        "episodes": data.episodes.iter().map(card_value).collect::<Vec<_>>(),
        "authors": data.authors.iter().map(card_value).collect::<Vec<_>>(),
    })
}

#[no_mangle]
pub extern "C" fn rustify_ios_new() -> *mut Bridge {
    #[cfg(all(target_os="ios",not(test)))]
    rustify_core::http_gate::initialize(rustify_core::user_data::data_dir().join("http-cooldown.json"));
    match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => Box::into_raw(Box::new(Bridge {
            runtime, session: Mutex::new(None),account_epoch:AtomicU64::new(0),lifecycle:RwLock::new(()),login_generation:AtomicU64::new(0),pending_login:Mutex::new(None),approved_login:Mutex::new(None),cancelled_login_ids:Mutex::new(Default::default()),session_offline:AtomicBool::new(false), player: Mutex::new(None), receiver: Mutex::new(None),
            connect_writes: Arc::new(connect_writes::ConnectWrites::default()),
            public_connect:Mutex::new(Arc::new(Mutex::new(connect_public::Cache::default()))),
            connect_foreground:AtomicBool::new(true),
            connect_enabled:AtomicBool::new(load_connect_enabled()),
            transfer_in_progress: AtomicBool::new(false),
            dj_cursor: Arc::new(Mutex::new(None)), dj_gate: Arc::new(dj_gate::DjGate::default()),
            dj_loading: Arc::new(AtomicBool::new(false)),
            dj_retry_after: Arc::new(AtomicU64::new(0)),
            downloads: offline::Downloads::default(),
            mixer: mix::Mixer::default(),
            spectrum: Mutex::new(SpectrumState::default()),
        })),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn rustify_ios_free(bridge: *mut Bridge) {
    if !bridge.is_null() { drop(Box::from_raw(bridge)); }
}

#[no_mangle]
pub unsafe extern "C" fn rustify_ios_request(
    bridge: *mut Bridge, action: *const c_char, payload: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if action.is_null() || payload.is_null() { return Err("Missing request".to_string()); }
        let bridge = bridge.as_ref().ok_or("Bridge unavailable")?;
        let action = CStr::from_ptr(action).to_str().map_err(|_| "Invalid action")?;
        let payload = CStr::from_ptr(payload).to_str().map_err(|_| "Invalid payload")?;
        let input = serde_json::from_str(payload).map_err(|_| "Invalid JSON")?;
        bridge.request(action, input)
    }));
    let response = match result {
        Ok(Ok(data)) => json!({ "ok": true, "data": data }),
        Ok(Err(error)) => json!({ "ok": false, "error": error }),
        Err(_) => json!({ "ok": false, "error": "Internal Rust error" }),
    };
    CString::new(response.to_string()).unwrap_or_default().into_raw()
}

#[no_mangle]
pub unsafe extern "C" fn rustify_ios_string_free(value: *mut c_char) {
    if !value.is_null() { drop(CString::from_raw(value)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_controls_and_receiver_status_share_the_429_deadline_through_the_swift_entrypoint() {
        let bridge = rustify_ios_new();
        assert!(!bridge.is_null());
        std::assert!(unsafe { &*bridge }.connect_writes.run::<()>(|| Err(("429".into(), Some(rustify_core::client::ConnectThrottle::RetryAfter(97))))).is_err());
        let call = |action: &str, payload: &str| -> Value {
            let action = CString::new(action).unwrap();
            let payload = CString::new(payload).unwrap();
            let raw = unsafe { rustify_ios_request(bridge, action.as_ptr(), payload.as_ptr()) };
            let v = unsafe { serde_json::from_str(CStr::from_ptr(raw).to_str().unwrap()).unwrap() };
            unsafe { rustify_ios_string_free(raw); }
            v
        };
        let status = call("connect_receiver_status", "{}");
        assert_eq!(status["ok"], true);
        assert!((96..=97).contains(&status["data"]["retry_after_seconds"].as_u64().unwrap()));
        for (action, input) in [("connect_command", r#"{"command":"next","device_id":"fixture"}"#),
                                ("connect_transfer", r#"{"device_id":"other"}"#)] {
            let response = call(action, input);
            assert_eq!(response["ok"], false);
            assert!(response["error"].as_str().unwrap().contains("(429)"));
        }
        unsafe { rustify_ios_free(bridge); }
    }

    #[test]
    fn ffi_returns_an_error_envelope_without_a_session() {
        let bridge = rustify_ios_new();
        assert!(!bridge.is_null());
        let action = CString::new("player_state").unwrap();
        let payload = CString::new("{}").unwrap();
        let response = unsafe { rustify_ios_request(bridge, action.as_ptr(), payload.as_ptr()) };
        let value: Value = unsafe { serde_json::from_str(CStr::from_ptr(response).to_str().unwrap()).unwrap() };
        assert_eq!(value["ok"], false);
        assert!(value["error"].as_str().unwrap().contains("Sign in"));
        unsafe { rustify_ios_string_free(response); rustify_ios_free(bridge); }
    }
}


#[cfg(test)]
mod account_epoch_tests{
    use super::*;
    #[test]
    fn old_or_missing_epoch_never_authorizes_new_account(){
        assert!(current_epoch_matches(0,false,&json!({})));
        assert!(current_epoch_matches(2,true,&json!({"account_epoch":2})));
        assert!(!current_epoch_matches(2,true,&json!({"account_epoch":1})));
        assert!(!current_epoch_matches(2,true,&json!({})));
    }
    #[test]
    fn exact_attempt_cancel_can_only_match_its_approved_epoch(){
        let ptr=rustify_ios_new();assert!(!ptr.is_null());let bridge=unsafe{&*ptr};
        let id="11111111-1111-1111-1111-111111111111";
        bridge.account_epoch.store(2,Ordering::Release);
        *bridge.approved_login.lock().unwrap()=Some(ApprovedLogin{id:id.into(),generation:1,previous_epoch:1,epoch:2,credentials:None});
        assert!(bridge.approved_cancel_matches(&json!({"attempt_id":id,"account_epoch":1})));
        assert!(!bridge.approved_cancel_matches(&json!({"attempt_id":"22222222-2222-2222-2222-222222222222","account_epoch":1})));
        bridge.account_epoch.store(3,Ordering::Release);
        assert!(!bridge.approved_cancel_matches(&json!({"attempt_id":id,"account_epoch":1})));
        unsafe{rustify_ios_free(ptr);}
    }
    #[test]
    fn canceled_uncommitted_approval_does_not_publish_or_advance_epoch(){
        let ptr=rustify_ios_new();assert!(!ptr.is_null());let bridge=unsafe{&*ptr};
        let id="11111111-1111-1111-1111-111111111111";
        *bridge.approved_login.lock().unwrap()=Some(ApprovedLogin{id:id.into(),generation:0,previous_epoch:0,epoch:1,
            credentials:Some(login::StoredSession{access_token:"fixture".into(),refresh_token:"fixture".into(),..Default::default()})});
        assert!(!bridge.approved_cancel_matches(&json!({"attempt_id":id,"account_epoch":0})));
        let status=bridge.request("login_cancel",json!({"attempt_id":id,"account_epoch":0})).unwrap();
        assert_eq!(status["authenticated"],false);assert_eq!(status["account_epoch"],0);
        assert!(bridge.approved_login.lock().unwrap().is_none());
        assert!(bridge.login_canceled(id,0));
        unsafe{rustify_ios_free(ptr);}
    }
    #[test]
    fn delayed_canceled_login_start_cannot_poison_the_newer_attempt(){
        let ptr=rustify_ios_new();assert!(!ptr.is_null());let bridge=unsafe{&*ptr};
        let old="11111111-1111-1111-1111-111111111111";
        let next="22222222-2222-2222-2222-222222222222";
        bridge.request("login_cancel",json!({"attempt_id":old,"account_epoch":0})).unwrap();
        let generation=bridge.begin_login_attempt(next).unwrap();
        assert!(bridge.begin_login_attempt(old).is_err());
        assert_eq!(bridge.login_generation.load(Ordering::Acquire),generation);
        assert!(!bridge.login_canceled(next,generation));
        assert!(bridge.pending_login.lock().unwrap().as_ref().is_some_and(|p|p.id==next&&p.generation==generation));
        bridge.request("login_cancel",json!({"attempt_id":next,"account_epoch":0})).unwrap();
        assert!(bridge.login_canceled(next,generation));
        unsafe{rustify_ios_free(ptr);}
    }
    #[test]
    fn already_reported_local_target_is_not_ready_without_a_native_player(){
        let ptr=rustify_ios_new();assert!(!ptr.is_null());let bridge=unsafe{&*ptr};
        let state=rustify_connect::ConnectState{connected:true,local_id:"fixture-phone".into(),cluster:Some(rustify_connect::ClusterView{
            active_device_id:"fixture-phone".into(),devices:vec![rustify_connect::DeviceView{id:"fixture-phone".into(),..Default::default()}],..Default::default()}),..Default::default()};
        assert!(connect_controller::confirmed_transfer(&state,"fixture-phone"));
        assert!(!bridge.transfer_ready(&state,"fixture-phone"));
        unsafe{rustify_ios_free(ptr);}
    }
    #[test]
    fn isolated_player_staging_never_uses_legacy_path_or_reuses_session(){
        let a=isolated_player_cache().unwrap();let b=isolated_player_cache().unwrap();
        assert_ne!(a.dir(),b.dir());assert_ne!(a.dir(),rustify_core::AudioCache::default_dir().dir());
        assert!(a.dir().starts_with(std::env::temp_dir()));let _=std::fs::remove_dir(a.dir());let _=std::fs::remove_dir(b.dir());
    }
}
