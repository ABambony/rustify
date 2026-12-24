//! Value-only C interface for Rustify's local playback rules.
//! No raw pointers, heap objects, callbacks, threads, I/O, or unwinding
//! cross this boundary. Use the matching `include/RustifyCore.h`.
#![deny(unsafe_op_in_unsafe_fn)]

mod ab_repeat;
use ab_repeat::{AbRepeat, AbRepeatAction, MIN_AB_GAP_MS};

/// Wire representation, not the layout or discriminants of a Rust enum.
/// A zero-initialized value is off. Invalid or unknown inputs are off.
#[repr(C)]
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub struct RustifyABState {
    pub phase: u32,
    pub reserved: u32,
    pub start_ms: u64,
    pub end_ms: u64,
}

impl From<RustifyABState> for AbRepeat {
    fn from(input: RustifyABState) -> Self {
        if input.reserved != 0 {
            return Self::Off;
        }
        match input.phase {
            1 if input.start_ms <= u64::MAX - MIN_AB_GAP_MS => Self::Start(input.start_ms),
            2 if input.end_ms.saturating_sub(input.start_ms) >= MIN_AB_GAP_MS => Self::Active {
                start_ms: input.start_ms,
                end_ms: input.end_ms,
            },
            _ => Self::Off,
        }
    }
}

impl From<AbRepeat> for RustifyABState {
    fn from(state: AbRepeat) -> Self {
        let (phase, start_ms, end_ms) = match state {
            AbRepeat::Off => (0, 0, 0),
            AbRepeat::Start(start_ms) => (1, start_ms, 0),
            AbRepeat::Active { start_ms, end_ms } => (2, start_ms, end_ms),
        };
        Self { phase, reserved: 0, start_ms, end_ms }
    }
}

/// Version of the C ABI, not the app version.
#[no_mangle]
pub extern "C" fn rustify_core_abi_version() -> u32 {
    1
}

/// Return the new marker state: 0 = clear, 1 = mark A, 2 = mark B.
/// Invalid commands keep the canonicalized previous state.
#[no_mangle]
pub extern "C" fn rustify_ab_apply(
    state: RustifyABState, action: u32, position_ms: u64, duration_ms: u64,
) -> RustifyABState {
    let mut state = AbRepeat::from(state);
    let action = match action {
        0 => AbRepeatAction::Clear,
        1 => AbRepeatAction::SetStart,
        2 => AbRepeatAction::SetEnd,
        _ => return state.into(),
    };
    state.apply(action, position_ms, duration_ms);
    state.into()
}

/// Evaluate a playback tick or EOF before queue advancement. At an EOF,
/// playing should reflect playback intent before completion (not AVPlayer.rate
/// after it has already dropped to zero). UINT64_MAX means no seek.
#[no_mangle]
pub extern "C" fn rustify_ab_loop_target(
    state: RustifyABState, position_ms: u64, duration_ms: u64, playing: u8, finished: u8,
) -> u64 {
    AbRepeat::from(state)
        .loop_target(position_ms, duration_ms, playing != 0, finished != 0)
        .unwrap_or(u64::MAX)
}

/// Constrain a manual seek to the selected interval, as on desktop.
#[no_mangle]
pub extern "C" fn rustify_ab_seek_target(state: RustifyABState, requested_ms: u64) -> u64 {
    AbRepeat::from(state).seek_target(requested_ms)
}

/// Sequential, already-playable context portion of upstream QueueModel.
/// The native caller owns occurrence order, an optional shuffle permutation
/// and up-next precedence. `current == -1` plus a forward step starts at 0.
/// Never returns an index outside [0, count); -1 means no valid next item.
#[no_mangle]
pub extern "C" fn rustify_queue_step(
    count: i32, current: i32, delta: i32, repeat_mode: i32, automatic: u8,
) -> i32 {
    if count <= 0 || !(-1..count).contains(&current)
        || !matches!(delta, -1 | 1) || !(0..=2).contains(&repeat_mode) {
        return -1;
    }
    if current == -1 {
        return if delta == 1 { 0 } else { -1 };
    }
    if delta == 1 {
        if automatic != 0 && repeat_mode == 2 {
            current
        } else if current < count - 1 {
            current + 1
        } else if repeat_mode == 1 {
            0
        } else {
            -1
        }
    } else if current > 0 {
        current - 1
    } else if repeat_mode == 1 {
        count - 1
    } else {
        -1
    }
}

/// Exact seed step in upstream shuffle_with_seed for Fisher-Yates shuffling.
/// Keep the current occurrence first, shuffle the rest starting with its last
/// index i down to 1, selecting `j = next_seed % (i+1)` at each step.
/// Pure playback ordering, not a source of secure randomness.
#[no_mangle]
pub extern "C" fn rustify_shuffle_next_seed(mut seed: u64) -> u64 {
    seed ^= seed << 13;
    seed ^= seed >> 7;
    seed ^= seed << 17;
    seed
}
