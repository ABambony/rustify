//! A single, application-scoped HTTP throttle. No request is replayed on 429.
//! Persist only numerical cooldowns, never identities, URL strings or payloads.
use crate::{client::{retry_after_seconds, explicit_retry_after_seconds, ConnectThrottle}, SpotifyError};
use serde::{Deserialize,Serialize};
use std::{path::PathBuf,sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,Ordering}},time::{Instant,SystemTime,UNIX_EPOCH}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Operation {
    PlayerState, Devices, Queue, PlayerWrite, WebApi, Catalog, CatalogGraph, Library, Auth, NativeState, NativeCluster, NativePublish, NativeInactive, NativeDetach, NativeCommand, Dealer, OptionalReport,
}
impl Operation {
    pub fn for_url(url:&str, write:bool)->Self {
        let Ok(url)=reqwest::Url::parse(url) else{return Self::Catalog;};
        if url.host_str()==Some("api.spotify.com") {
            let path=url.path();
            if path.starts_with("/v1/me/player") {
                return if write {Self::PlayerWrite} else if path.ends_with("/devices"){Self::Devices}
                    else if path.ends_with("/queue"){Self::Queue}else{Self::PlayerState};
            }
            Self::WebApi
        }else if url.host_str()==Some("accounts.spotify.com"){Self::Auth}
        else if url.path().starts_with("/pathfinder/"){Self::CatalogGraph}
        else if url.path().starts_with("/playlist/")||url.path().starts_with("/collection/"){Self::Library}
        else{Self::Catalog}
    }
    fn public(self)->bool{matches!(self,Self::PlayerState|Self::Devices|Self::Queue|Self::PlayerWrite|Self::WebApi)}
    fn label(self)->&'static str{
        match self{Self::PlayerState=>"public_player",Self::Devices=>"public_devices",Self::Queue=>"public_queue",
            Self::PlayerWrite=>"public_write",Self::WebApi=>"public_metadata",Self::Catalog=>"catalog",
            Self::CatalogGraph=>"catalog_graph",Self::Library=>"library",
            Self::Auth=>"auth",Self::NativeState=>"native_state",Self::NativeCluster=>"native_cluster",Self::NativePublish=>"native_publish",
            Self::NativeInactive=>"native_inactive",Self::NativeDetach=>"native_detach",Self::NativeCommand=>"native_command",Self::Dealer=>"dealer",Self::OptionalReport=>"optional_report"}
    }
}

#[derive(Clone,Copy,Default,Serialize,Deserialize)]
#[serde(default)]
struct Saved {
    retry_until_ms:u64,
    quota:bool,
    quota_probe_allowed:bool,
    probe_until_ms:u64,
}
fn now_ms()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis().min(u64::MAX as u128) as u64}
struct State {
    saved:Saved,
    retry:Option<(Instant,u64)>,
    probe:Option<(Instant,u64)>,
    blocked:std::collections::HashSet<&'static str>,
}
impl State{
    fn new(saved:Saved)->Self{
        let now=now_ms();
        let residual=|ms:u64|{let left=ms.saturating_sub(now).div_ceil(1000);(left>0).then(||(Instant::now(),left))};
        Self{saved,retry:residual(saved.retry_until_ms),probe:residual(saved.probe_until_ms),blocked:Default::default()}
    }
    fn left(t:Option<(Instant,u64)>)->u64{t.map_or(0,|(start,seconds)|seconds.saturating_sub(start.elapsed().as_secs()))}
    fn status(&self)->Status{
        Status{retry_after:Self::left(self.retry),quota:self.saved.quota,quota_probe_allowed:self.saved.quota_probe_allowed,quota_probe_wait:Self::left(self.probe)}
    }
}
#[derive(Clone,Copy,Debug,Default)]
pub struct Status{pub retry_after:u64,pub quota:bool,pub quota_probe_allowed:bool,pub quota_probe_wait:u64}
impl Status{
    fn throttle(self,op:Operation)->Option<ConnectThrottle>{
        if self.quota&&op.public(){Some(ConnectThrottle::QuotaExceeded{retry_after:self.quota_probe_wait.max(self.retry_after)})}
        else if self.retry_after>0{Some(ConnectThrottle::RetryAfter(self.retry_after))}
        else{None}
    }
}
pub struct Gate {
    serial:tokio::sync::Mutex<()>,
    state:Mutex<State>,
    path:Option<PathBuf>,
}
impl Gate{
    pub fn new(path:Option<PathBuf>)->Self{
        let saved=path.as_ref().and_then(|p|std::fs::read(p).ok())
            .and_then(|d|serde_json::from_slice(&d).ok()).unwrap_or_default();
        Self{serial:tokio::sync::Mutex::new(()),state:Mutex::new(State::new(saved)),path}
    }
    pub fn status(&self)->Status{self.state.lock().unwrap_or_else(|e|e.into_inner()).status()}
    fn persist(&self,state:&State){
        if let Some(path)=&self.path {
            if let Some(parent)=path.parent(){let _=std::fs::create_dir_all(parent);}
            let tmp=path.with_extension("tmp");
            if let Ok(bytes)=serde_json::to_vec(&state.saved) {
                if std::fs::write(&tmp,bytes).is_ok(){let _=std::fs::rename(tmp,path);}
            }
        }
    }
    fn log(&self,op:Operation,status:u16,retry:u64,quota:bool,source:&'static str){
        use std::io::Write;
        if cfg!(test){return;}
        if let Some(path)=&self.path{
            let path=path.with_file_name("http-status.log");
            let reset=path.metadata().is_ok_and(|m|m.len()>=64*1024);
            if let Ok(mut f)=std::fs::OpenOptions::new().create(true).write(true).truncate(reset).append(!reset).open(path){
                let _=writeln!(f,"{} class={} status={} retry_after={} quota={} source={}",now_ms(),op.label(),status,retry,quota,source);
            }
        }
    }
    fn hold(&self,seconds:u64,quota:bool,probe_allowed:bool){
        let mut s=self.state.lock().unwrap_or_else(|e|e.into_inner());
        let seconds=seconds.max(1).max(State::left(s.retry));
        s.blocked.clear();
        s.retry=Some((Instant::now(),seconds));
        s.saved.retry_until_ms=now_ms().saturating_add(seconds.saturating_mul(1000));
        if quota{
            let wait=seconds.max(900).max(State::left(s.probe));
            s.saved.quota=true;s.saved.quota_probe_allowed=probe_allowed;
            s.probe=Some((Instant::now(),wait));
            s.saved.probe_until_ms=now_ms().saturating_add(wait.saturating_mul(1000));
        }
        self.persist(&s);
    }
    fn start_probe(&self){
        let mut s=self.state.lock().unwrap_or_else(|e|e.into_inner());
        s.probe=Some((Instant::now(),900));
        s.saved.probe_until_ms=now_ms().saturating_add(900_000);
        self.persist(&s);
    }
    fn clear_quota(&self){
        let mut s=self.state.lock().unwrap_or_else(|e|e.into_inner());
        s.saved.quota=false;s.saved.quota_probe_allowed=false;s.saved.probe_until_ms=0;s.blocked.clear();s.probe=None;
        self.persist(&s);
    }
    pub async fn send(&self,request:reqwest::RequestBuilder,op:Operation,explicit_probe:bool)->Result<reqwest::Response,SpotifyError>{
        self.send_cancelable(request,op,explicit_probe,None).await
    }
    pub async fn send_cancelable(&self,request:reqwest::RequestBuilder,op:Operation,explicit_probe:bool,cancel:Option<&AtomicBool>)->Result<reqwest::Response,SpotifyError>{
        self.send_checked(request,op,explicit_probe,cancel,None).await
    }
    pub async fn send_checked(&self,request:reqwest::RequestBuilder,op:Operation,explicit_probe:bool,cancel:Option<&AtomicBool>,validate:Option<&(dyn Fn()->Result<(),SpotifyError>+Sync)>)->Result<reqwest::Response,SpotifyError>{
        // Optional reports only wait briefly; never build a waiting train behind user-facing work.
        let _permit=if op==Operation::OptionalReport{
            tokio::time::timeout(std::time::Duration::from_millis(200),self.serial.lock()).await.map_err(|_|SpotifyError::Io(std::io::Error::other("optional reporting deferred")))?
        }else{
            tokio::time::timeout(std::time::Duration::from_secs(8),self.serial.lock()).await
                .map_err(|_|SpotifyError::Io(std::io::Error::new(std::io::ErrorKind::WouldBlock,"Spotify request queue busy; try again.")))?
        };
        if cancel.is_some_and(|c|c.load(Ordering::Acquire)){return Err(SpotifyError::Io(std::io::Error::other("request canceled")));}
        let status=self.status();
        let can_probe=explicit_probe&&op==Operation::PlayerState&&status.quota&&status.quota_probe_allowed&&status.quota_probe_wait==0&&status.retry_after==0;
        if let Some(throttle)=status.throttle(op){
            if !can_probe{
                let mut s=self.state.lock().unwrap_or_else(|e|e.into_inner());
                if s.blocked.insert(op.label()){
                    self.log(op,429,status.retry_after.max(status.quota_probe_wait),status.quota&&op.public(),"local_hold");
                }
                return Err(throttle_error(throttle));
            }
        }
        // Recheck target/occurrence after waiting behind another HTTP request.
        if let Some(validate)=validate{validate()?;}
        if can_probe{self.start_probe();}
        // reqwest's async default has no total timeout. Bound header and body
        // so a dead connection cannot hold this process gate or account lifecycle.
        let seconds=match op{Operation::OptionalReport=>5,Operation::Dealer=>12,
            Operation::NativeCluster|Operation::NativePublish|Operation::NativeInactive|Operation::NativeDetach|Operation::NativeCommand|Operation::NativeState=>8,
            Operation::PlayerWrite=>12,_=>15};
        let mut response=request.timeout(std::time::Duration::from_secs(seconds)).send().await.map_err(|e|SpotifyError::Http(e.without_url()))?;
        let http=response.status().as_u16();
        if http==429{
            let retry=retry_after_seconds(response.headers());
            let probe_allowed=explicit_retry_after_seconds(response.headers()).is_some();
            // Install the header deadline before inspecting the (potentially incomplete) body.
            self.hold(retry,false,false);
            // The body is only used for the documented quota marker, never
            // logged or retained. Cap the amount consumed while holding the gate.
            let quota=if op.public(){
                let mut bytes=Vec::new();let mut complete=true;
                loop{match response.chunk().await{
                    Ok(Some(chunk)) if bytes.len().saturating_add(chunk.len())<=16_384=>bytes.extend_from_slice(&chunk),
                    Ok(None)=>break,
                    _=>{complete=false;break;}
                }}
                complete&&serde_json::from_slice::<serde_json::Value>(&bytes).ok()
                    .is_some_and(|v|v["error"]["reason"]=="QUOTA_EXCEEDED"||v["reason"]=="QUOTA_EXCEEDED")
            }else{false};
            if quota{self.hold(retry,true,probe_allowed);}
            self.log(op,http,retry,quota,"server");
            return Err(throttle_error(if quota{ConnectThrottle::QuotaExceeded{retry_after:retry}}else{ConnectThrottle::RetryAfter(retry)}));
        }
        if can_probe&&response.status().is_success(){self.clear_quota();}
        self.log(op,http,0,false,"server");
        Ok(response)
    }
}
fn throttle_error(throttle:ConnectThrottle)->SpotifyError{
    let (retry,reason)=match throttle{ConnectThrottle::RetryAfter(s)=>(s,"RATE_LIMITED"),ConnectThrottle::QuotaExceeded{retry_after}=>(retry_after,"QUOTA_EXCEEDED")};
    SpotifyError::Status{status:429,body:serde_json::json!({"reason":reason,"retry_after":retry}).to_string()}
}
pub fn throttle_from_error(e:&SpotifyError)->Option<ConnectThrottle>{
    let SpotifyError::Status{status:429,body}=e else{return None;};
    let v:serde_json::Value=serde_json::from_str(body).ok()?;
    let retry=v["retry_after"].as_u64()?;
    Some(if v["reason"]=="QUOTA_EXCEEDED"{ConnectThrottle::QuotaExceeded{retry_after:retry}}else{ConnectThrottle::RetryAfter(retry)})
}
static GATE:OnceLock<Arc<Gate>>=OnceLock::new();
/// Enabled once by the iOS bridge before any session/network work. Never replaced by sign-out, proxy change or receiver reconnect.
pub fn initialize(path:PathBuf){let _=GATE.get_or_init(||Arc::new(Gate::new(Some(path))));}
pub fn shared()->Option<Arc<Gate>>{GATE.get().cloned()}
pub fn status()->Status{shared().map_or(Status::default(),|g|g.status())}
pub async fn send(request:reqwest::RequestBuilder,op:Operation,probe:bool)->Result<reqwest::Response,SpotifyError>{
    send_cancelable(request,op,probe,None).await
}
pub async fn send_cancelable(request:reqwest::RequestBuilder,op:Operation,probe:bool,cancel:Option<&AtomicBool>)->Result<reqwest::Response,SpotifyError>{
    send_checked(request,op,probe,cancel,None).await
}
pub async fn send_checked(request:reqwest::RequestBuilder,op:Operation,probe:bool,cancel:Option<&AtomicBool>,validate:Option<&(dyn Fn()->Result<(),SpotifyError>+Sync)>)->Result<reqwest::Response,SpotifyError>{
    match shared(){
        Some(g)=>g.send_checked(request,op,probe,cancel,validate).await,
        None if cancel.is_some_and(|c|c.load(Ordering::Acquire))=>Err(SpotifyError::Io(std::io::Error::other("request canceled"))),
        None=>{
            if let Some(validate)=validate{validate()?;}
            request.send().await.map_err(Into::into)
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::io::{Read,Write};
    use std::time::Duration;
    #[tokio::test]
    async fn shared_retry_gate_stops_queued_routes_and_survives_reopen(){
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/",listener.local_addr().unwrap());
        let server=std::thread::spawn(move||{
            let(mut s,_)=listener.accept().unwrap();
            let _=s.read(&mut[0;4096]).unwrap();
            s.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 97\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(listener.accept().is_err(),"unexpected additional request");
        });
        let path=std::env::temp_dir().join(format!("rustify-rate-{}-{}.json",std::process::id(),now_ms()));
        let g=Gate::new(Some(path.clone()));let c=reqwest::Client::new();
        let e=g.send(c.get(&url),Operation::PlayerState,false).await.unwrap_err();
        assert_eq!(throttle_from_error(&e),Some(ConnectThrottle::RetryAfter(97)));
        for op in [Operation::Dealer,Operation::Catalog,Operation::PlayerWrite,Operation::Devices,Operation::Queue,Operation::OptionalReport]{
            assert!(g.send(c.get(&url),op,true).await.is_err());
        }
        assert!(Gate::new(Some(path.clone())).status().retry_after>=96);
        server.join().unwrap();let _=std::fs::remove_file(path);
    }
    #[tokio::test]
    async fn quota_probe_must_be_single_explicit_player_read_after_deadline(){
        let g=Gate::new(None);
        g.hold(2,true,true);
        let c=reqwest::Client::new();
        let url="http://127.0.0.1:1/";
        for op in [Operation::PlayerState,Operation::PlayerWrite,Operation::Queue]{
            let e=g.send(c.get(url),op,true).await.unwrap_err();
            assert!(matches!(throttle_from_error(&e),Some(ConnectThrottle::QuotaExceeded{..})));
        }
        {let mut s=g.state.lock().unwrap();s.retry=None;s.probe=None;}
        for op in [Operation::PlayerWrite,Operation::Devices,Operation::Queue,Operation::WebApi]{
            assert!(g.send(c.get(url),op,true).await.is_err());
        }
        assert!(g.send(c.get(url),Operation::PlayerState,false).await.is_err());
        let _=g.send(c.get(url),Operation::PlayerState,true).await;
        assert!(g.status().quota&&g.status().quota_probe_wait>0);
    }
    #[tokio::test]
    async fn quota_without_reset_is_terminal_even_after_time_and_reopen(){
        let path=std::env::temp_dir().join(format!("rustify-quota-{}-{}.json",std::process::id(),now_ms()));
        let g=Gate::new(Some(path.clone()));
        g.hold(1,true,false);
        let restored=Gate::new(Some(path.clone()));
        {let mut s=restored.state.lock().unwrap();s.retry=None;s.probe=None;}
        assert!(restored.status().quota&&!restored.status().quota_probe_allowed);
        let c=reqwest::Client::new();
        let r=restored.send(c.get("http://127.0.0.1:1"),Operation::PlayerState,true).await;
        assert!(matches!(throttle_from_error(&r.unwrap_err()),Some(ConnectThrottle::QuotaExceeded{..})));
        let _=std::fs::remove_file(path);
    }
    #[tokio::test]
    async fn queued_canceled_request_never_hits_transport(){
        let g=Gate::new(None);
        let cancel=AtomicBool::new(false);
        let permit=g.serial.lock().await;
        let c=reqwest::Client::new();
        let task=g.send_cancelable(c.get("http://127.0.0.1:1"),Operation::Devices,false,Some(&cancel));
        let release=async{cancel.store(true,Ordering::Release);drop(permit);};
        let (result,_)=tokio::join!(task,release);
        assert!(matches!(result,Err(SpotifyError::Io(ref e)) if e.to_string()=="request canceled"));
    }
    #[tokio::test]
    async fn queued_command_rechecks_observed_generation_before_any_write(){
        let gate=Gate::new(None);
        let permit=gate.serial.lock().await;
        let generation=std::sync::atomic::AtomicU64::new(4);
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url=format!("http://{}/",listener.local_addr().unwrap());let client=reqwest::Client::new();
        let validate=|| if generation.load(Ordering::Acquire)==4{Ok(())}else{Err(SpotifyError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted,"Playback changed.")))};
        let write=gate.send_checked(client.put(url),Operation::PlayerWrite,false,None,Some(&validate));
        let change=async{generation.store(5,Ordering::Release);drop(permit);};
        let (result,_)=tokio::join!(write,change);
        assert!(matches!(result,Err(SpotifyError::Io(ref e)) if e.kind()==std::io::ErrorKind::Interrupted));
        assert!(listener.accept().is_err(),"stale queued command reached wire");
    }
    #[test]
    fn persisted_gate_is_read_by_a_fresh_process(){
        let path=std::env::temp_dir().join(format!("rustify-gate-child-{}-{}.json",std::process::id(),now_ms()));
        let g=Gate::new(Some(path.clone()));g.hold(97,true,false);
        let child=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","http_gate::tests::restore_gate_in_child","--nocapture"])
            .env("RUSTIFY_GATE_TEST_STATE",&path).output().unwrap();
        assert!(child.status.success(),"{}",String::from_utf8_lossy(&child.stdout));
        assert!(String::from_utf8_lossy(&child.stdout).contains("RESTORE_OK"));
        let _=std::fs::remove_file(path);
    }
    #[test]
    fn restore_gate_in_child(){
        let Some(path)=std::env::var_os("RUSTIFY_GATE_TEST_STATE")else{return;};
        let g=Gate::new(Some(PathBuf::from(path)));let s=g.status();
        assert!(s.retry_after>=90&&s.quota&&!s.quota_probe_allowed);
        println!("RESTORE_OK");
    }
    #[tokio::test]
    async fn explicit_service_deadline_probe_can_clear_only_on_success(){
        let g=Gate::new(None);g.hold(2,true,true);
        {let mut s=g.state.lock().unwrap();s.retry=None;s.probe=None;}
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/",listener.local_addr().unwrap());
        let server=std::thread::spawn(move||{
            let(mut s,_)=listener.accept().unwrap();
            let _=s.read(&mut[0;4096]).unwrap();
            s.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let c=reqwest::Client::new();
        assert!(g.send(c.get(&url),Operation::PlayerState,false).await.is_err());
        assert_eq!(g.send(c.get(&url),Operation::PlayerState,true).await.unwrap().status().as_u16(),204);
        assert!(!g.status().quota);server.join().unwrap();
    }
    #[test]
    fn classification_never_contains_url_or_identity(){
        assert_eq!(Operation::for_url("https://api.spotify.com/v1/me/player/devices?token=redacted",false),Operation::Devices);
        assert_eq!(Operation::for_url("https://api.spotify.com/v1/me/player/queue?device_id=redacted",true),Operation::PlayerWrite);
        assert_eq!(Operation::for_url("https://api.spotify.com/v1/me/player/queue",false),Operation::Queue);
        assert_eq!(Operation::for_url("https://api.spotify.com/v1/me/player",false),Operation::PlayerState);
    }
}
