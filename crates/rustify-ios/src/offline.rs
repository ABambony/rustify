//! Native iOS offline capability boundary.
//!
//! Older builds wrote a single app-container manifest without account
//! provenance. This version deliberately does not read that manifest, delete
//! it, or start provider-media downloads. Local Files remains independent.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const UNAVAILABLE: &str =
    "Provider offline downloads are unavailable on this iPhone. Imported local audio is still available.";

#[derive(Clone, Default)]
pub struct Downloads(Arc<Mutex<Option<Arc<AtomicBool>>>>);

impl Downloads {
    /// An explicit capability result, never account-specific or unscoped data.
    pub fn status(&self) -> Value {
        json!({"available": false, "unavailable_reason": UNAVAILABLE,
            "active": null, "last_error": null, "playlists": [], "tracks": []})
    }

    pub fn is_idle(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).is_none()
    }

    /// Cancellation remains safe even when there is no active job. No cached
    /// files are touched; an unattributed previous account may own them.
    pub fn cancel(&self) -> Result<Value, String> {
        if let Some(cancel) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            cancel.store(true, Ordering::Release);
        }
        Ok(json!({}))
    }

    /// Wait for any already admitted worker to acknowledge cancellation. A
    /// timeout is not an affirmative completion; a new session stays gated
    /// until is_idle() is true. This code cannot start a provider download.
    pub fn cancel_and_wait(&self, deadline: Duration) -> bool {
        let _ = self.cancel();
        let since = Instant::now();
        while !self.is_idle() && since.elapsed() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        self.is_idle()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_capability_exposes_no_legacy_manifest_or_tracks() {
        let status = Downloads::default().status();
        assert_eq!(status["available"], false);
        assert_eq!(status["active"], Value::Null);
        assert!(status["playlists"].as_array().unwrap().is_empty());
        assert!(status["tracks"].as_array().unwrap().is_empty());
    }

    #[test]
    fn logout_waits_for_worker_ack_or_remains_gated() {
        let worker = Downloads::default();
        let token = Arc::new(AtomicBool::new(false));
        *worker.0.lock().unwrap() = Some(token.clone());
        let clone = worker.clone();
        let observed = token.clone();
        let job = std::thread::spawn(move || {
            while !observed.load(Ordering::Acquire) { std::thread::yield_now(); }
            *clone.0.lock().unwrap() = None;
        });
        assert!(worker.cancel_and_wait(Duration::from_secs(1)));
        job.join().unwrap();

        *worker.0.lock().unwrap() = Some(Arc::new(AtomicBool::new(false)));
        assert!(!worker.cancel_and_wait(Duration::from_millis(20)));
        assert!(!worker.is_idle());
        assert!(worker.0.lock().unwrap().as_ref().unwrap().load(Ordering::Acquire));
    }
}
