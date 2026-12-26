//! Serialize explicit Connect commands, without locking local state reads while HTTP is pending.
use std::sync::Mutex;
use std::time::Instant;
use std::sync::atomic::{AtomicBool, Ordering};
use rustify_core::client::ConnectThrottle;

#[derive(Default)]
pub(super) struct ConnectWrites {
    serial: Mutex<()>,
    retry: Mutex<Option<(Instant, u64)>>,
    quota: AtomicBool,
    // A quota probe is only permitted by a later explicit Refresh, never
    // by the periodic observer, and no sooner than the server's deadline.
    quota_probe_after: Mutex<Option<(Instant,u64)>>,
}

pub(super) fn retry_message(seconds: u64) -> String {
    format!("Spotify Connect rate limited (429). Retry in {seconds}s.")
}

impl ConnectWrites {
    pub fn quota_exceeded(&self)->bool { self.quota.load(Ordering::Acquire)||rustify_core::http_gate::status().quota }
    pub fn quota_probe_allowed(&self)->bool{
        let status=rustify_core::http_gate::status();!status.quota||status.quota_probe_allowed
    }
    pub fn quota_probe_wait(&self)->u64 {
        self.quota_probe_after.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
            .map_or(0,|(start,secs)|secs.saturating_sub(start.elapsed().as_secs())).max(rustify_core::http_gate::status().quota_probe_wait)
    }
    pub fn held(&self)->bool { self.quota_exceeded() || self.remaining()>0 }

    pub fn remaining(&self) -> u64 {
        self.retry.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .map_or(0, |(start, seconds)| seconds.saturating_sub(start.elapsed().as_secs())).max(rustify_core::http_gate::status().retry_after)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.quota_exceeded(){return Err("Spotify API quota exhausted (429). Remote commands are unavailable until the app's quota is restored.".into());}
        let seconds = self.remaining();
        if seconds > 0 { Err(retry_message(seconds)) } else { Ok(()) }
    }

    pub fn run<T>(
        &self, send_once: impl FnOnce() -> Result<T, (String, Option<ConnectThrottle>)>,
    ) -> Result<T, String> {
        let _single_command = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        self.check()?;
        self.record(send_once())
    }

    pub fn run_refresh<T>(&self, explicit:bool, fetch_once:impl FnOnce()->Result<T,(String,Option<ConnectThrottle>)>)->Result<T,String>{
        let _single_command=self.serial.lock().unwrap_or_else(|e|e.into_inner());
        if self.quota_exceeded() {
            if !explicit || !self.quota_probe_allowed() || self.quota_probe_wait()>0 {return self.check().map(|_|unreachable!());}
            // One deliberate check after the reported deadline. The hold
            // remains set until Spotify actually responds successfully.
            *self.quota_probe_after.lock().unwrap_or_else(|e|e.into_inner())=Some((Instant::now(),900));
            let result=self.record(fetch_once());
            if result.is_ok(){
                self.quota.store(false,Ordering::Release);
                *self.quota_probe_after.lock().unwrap_or_else(|e|e.into_inner())=None;
            }
            return result;
        }
        self.check()?;
        self.record(fetch_once())
    }

    fn record<T>(&self,result:Result<T,(String,Option<ConnectThrottle>)>)->Result<T,String>{
        match result {
            Err((_, Some(ConnectThrottle::QuotaExceeded { retry_after }))) => {
                self.quota.store(true,Ordering::Release);
                *self.quota_probe_after.lock().unwrap_or_else(|e|e.into_inner())=Some((Instant::now(),retry_after.max(900)));
                self.check()?;
                unreachable!()
            }
            Err((_, Some(ConnectThrottle::RetryAfter(seconds)))) => {
                let seconds = seconds.max(1);
                *self.retry.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), seconds));
                Err(retry_message(seconds))
            }
            other => other.map_err(|(error, _)| error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn exhausted_quota_blocks_all_further_writes_even_after_retry_time() {
        let writes=ConnectWrites::default();
        assert!(writes.run::<()>(||Err(("quota".into(),Some(ConnectThrottle::QuotaExceeded { retry_after:20 })))).is_err());
        assert!(writes.quota_exceeded() && writes.held());
        assert!(writes.run::<()>(||panic!("quota must block request")).is_err());
        assert_eq!(writes.remaining(),0);
    }

    #[test]
    fn official_reads_and_writes_share_limit_and_manual_quota_probe_is_bounded(){
        let writes=ConnectWrites::default();
        assert!(writes.run_refresh::<()>(false,||Err(("rate".into(),Some(ConnectThrottle::RetryAfter(45))))).is_err());
        assert!(writes.run::<()>(||panic!("read throttle must block write")).is_err());
        assert!(writes.run_refresh::<()>(true,||panic!("explicit refresh cannot bypass Retry-After")).is_err());
        *writes.retry.lock().unwrap()=None;
        assert!(writes.run::<()>(||Err(("quota".into(),Some(ConnectThrottle::QuotaExceeded{retry_after:1800})))).is_err());
        assert!(writes.run_refresh::<()>(true,||panic!("quota probe before server deadline")).is_err());
        *writes.quota_probe_after.lock().unwrap()=Some((Instant::now()-Duration::from_secs(1801),1800));
        assert!(writes.run_refresh::<()>(false,||panic!("automatic quota probe forbidden")).is_err());
        writes.run_refresh(true,||Ok(())).unwrap();
        assert!(!writes.held());
    }

    #[test]
    fn simultaneous_taps_send_only_one_command_and_do_not_replay_after_the_deadline() {
        let writes = Arc::new(ConnectWrites::default());
        let arrived = Arc::new(Barrier::new(5));
        let sends = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..4).map(|_| {
            let (writes, arrived, sends) = (writes.clone(), arrived.clone(), sends.clone());
            std::thread::spawn(move || {
                arrived.wait();
                writes.run::<()>(|| {
                    sends.fetch_add(1, Ordering::Relaxed);
                    Err(("Too Many Requests".into(), Some(ConnectThrottle::RetryAfter(97))))
                })
            })
        }).collect();
        arrived.wait();
        for t in threads { assert!(t.join().unwrap().unwrap_err().contains("(429)")); }
        assert_eq!(sends.load(Ordering::Relaxed), 1);
        assert!(writes.remaining() > 0);
        // Model time passing: do not make a new request unless another user action arrives.
        *writes.retry.lock().unwrap() = Some((Instant::now() - Duration::from_secs(98), 97));
        assert_eq!(writes.remaining(), 0);
        assert_eq!(sends.load(Ordering::Relaxed), 1);
        writes.run(|| { sends.fetch_add(1, Ordering::Relaxed); Ok(()) }).unwrap();
        assert_eq!(sends.load(Ordering::Relaxed), 2);
    }
}
