use std::collections::VecDeque;
use std::sync::Mutex;
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct DjGate(Mutex<State>);

#[derive(Default)]
struct State {
    epoch: u64,
    highest_serial: u64,
    job: Option<(String, oneshot::Sender<()>)>,
    cancelled: VecDeque<String>,
}

pub(super) struct Ticket {
    pub(super) epoch: u64,
    pub(super) cancel: oneshot::Receiver<()>,
}

impl State {
    fn cancel_job(&mut self) {
        if let Some((_, sender)) = self.job.take() { let _ = sender.send(()); }
        self.epoch = self.epoch.wrapping_add(1);
    }
}

impl DjGate {
    pub(super) fn begin(&self, id: String, serial: Option<u64>) -> Result<Ticket, String> {
        if id.is_empty() || id.len() > 128 { return Err("Invalid DJ request ID".into()); }
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let serial = serial.unwrap_or_else(|| state.highest_serial.saturating_add(1));
        if state.cancelled.contains(&id) || serial <= state.highest_serial {
            return Err("DJ request cancelled".into());
        }
        state.highest_serial = serial;
        state.cancel_job();
        let (send, recv) = oneshot::channel();
        state.job = Some((id, send));
        Ok(Ticket { epoch: state.epoch, cancel: recv })
    }

    pub(super) fn cancel(&self, id: &str) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.job.as_ref().is_some_and(|(key, _)| key == id) { state.cancel_job(); }
        // A cancellation may arrive before the concurrent bridge dispatch of
        // its request. A bounded tombstone prevents that request starting.
        if !id.is_empty() && id.len() <= 128 {
            state.cancelled.push_back(id.to_owned());
            while state.cancelled.len() > 32 { state.cancelled.pop_front(); }
        }
    }

    pub(super) fn invalidate(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).cancel_job();
    }

    pub(super) fn idle_epoch(&self) -> Option<u64> {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.job.is_none().then_some(state.epoch)
    }

    pub(super) fn if_idle<F, T>(&self, epoch: u64, apply: F) -> Option<T>
    where F: FnOnce() -> T {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.epoch != epoch || state.job.is_some() { return None; }
        Some(apply())
    }

    pub(super) fn complete<F, T>(&self, epoch: u64, apply: F) -> Option<T>
    where F: FnOnce() -> T {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.epoch != epoch || state.job.is_none() { return None; }
        state.job.take();
        // Apply while the gate is held. Cancel and completing a DJ request
        // have a single linearization point; a stale completion cannot play.
        Some(apply())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_and_late_requests_do_not_apply() {
        let gate = DjGate::default();
        let first = gate.begin("old".into(), Some(1)).unwrap();
        gate.cancel("old");
        assert!(gate.complete(first.epoch, || panic!("stale result")).is_none());
        gate.cancel("not-yet-arrived");
        assert!(gate.begin("not-yet-arrived".into(), Some(2)).is_err());
        let next = gate.begin("new".into(), Some(3)).unwrap();
        assert!(gate.begin("late".into(), Some(2)).is_err());
        assert_eq!(gate.complete(next.epoch, || 42), Some(42));
        let automatic = gate.idle_epoch().unwrap();
        let explicit = gate.begin("explicit".into(), Some(4)).unwrap();
        assert!(gate.if_idle(automatic, || panic!("old automatic result")).is_none());
        gate.invalidate();
        assert!(gate.complete(explicit.epoch, || panic!("after context change")).is_none());
    }
}
