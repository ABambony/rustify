use rustify_ios_core::*;

fn active(a: u64, b: u64, duration: u64) -> RustifyABState {
    let off = RustifyABState::default();
    let marked = rustify_ab_apply(off, 1, a, duration);
    rustify_ab_apply(marked, 2, b, duration)
}

#[test]
fn caller_owns_state_per_occurrence() {
    let first = active(10, 510, 520);
    let second = RustifyABState::default();
    assert_eq!(first.phase, 2);
    assert_eq!(second.phase, 0);
    assert_eq!(rustify_ab_loop_target(first, 510, 520, 1, 0), 10);
    assert_eq!(rustify_ab_loop_target(second, 510, 520, 1, 0), u64::MAX);
    assert_eq!(rustify_ab_apply(first, 0, 0, 0), second);
    assert_eq!(rustify_ab_apply(first, 6, 50, 500), first);
}

#[test]
fn pause_tail_and_manual_seek_match_desktop() {
    let s = active(220, 1720, 1720);
    assert_eq!(rustify_ab_loop_target(s, 0, 1720, 1, 0), 220);
    assert_eq!(rustify_ab_loop_target(s, 1720, 1720, 0, 1), u64::MAX);
    assert_eq!(rustify_ab_loop_target(s, 1719, 1720, 1, 0), u64::MAX);
    assert_eq!(rustify_ab_loop_target(s, 1720, 1720, 1, 1), 220);
    assert_eq!(rustify_ab_loop_target(s, 1720, 1719, 1, 1), u64::MAX);
    assert_eq!(rustify_ab_seek_target(s, 200), 220);
    assert_eq!(rustify_ab_seek_target(s, 300), 300);
    assert_eq!(rustify_ab_seek_target(s, 1720), 220);
}

#[test]
fn boundaries_do_not_collide_with_sentinel() {
    let s = active(u64::MAX - 500, u64::MAX, u64::MAX);
    assert_eq!(s.phase, 2);
    assert_eq!(rustify_ab_loop_target(s, u64::MAX, u64::MAX, 1, 0), u64::MAX - 500);
    let s = active(u64::MAX - 499, u64::MAX, u64::MAX);
    assert_eq!(s.phase, 0);
}

#[test]
fn foreign_or_stale_state_is_canonicalized() {
    let off = RustifyABState::default();
    let mut s = active(0, 500, 500);
    s.reserved = 1;
    assert_eq!(rustify_ab_apply(s, 77, 0, 0), off);
    s.reserved = 0;
    s.end_ms = 1;
    assert_eq!(rustify_ab_seek_target(s, 555), 555);
    assert_eq!(rustify_ab_loop_target(s, 500, 500, 1, 0), u64::MAX);
    s.phase = u32::MAX;
    s.end_ms = u64::MAX;
    assert_eq!(rustify_ab_apply(s, 77, 0, 0), off);
}

#[test]
fn every_mode_distinguishes_manual_and_natural_end() {
    assert_eq!(rustify_queue_step(3, 2, 1, 0, 1), -1);
    assert_eq!(rustify_queue_step(3, 2, 1, 1, 1), 0);
    assert_eq!(rustify_queue_step(3, 2, 1, 2, 1), 2);
    assert_eq!(rustify_queue_step(3, 1, 1, 2, 0), 2);
    assert_eq!(rustify_queue_step(3, 2, 1, 2, 0), -1);
    assert_eq!(rustify_queue_step(3, 0, -1, 1, 0), 2);
    assert_eq!(rustify_queue_step(3, 0, -1, 2, 0), -1);
    assert_eq!(rustify_queue_step(3, 1, -1, 2, 1), 0);
    assert_eq!(rustify_queue_step(1, 0, 1, 0, 1), -1);
    assert_eq!(rustify_queue_step(1, 0, 1, 2, 1), 0);
    assert_eq!(rustify_queue_step(1, 0, 1, 1, 0), 0);
}

#[test]
fn invalid_queue_inputs_never_become_indices() {
    for count in [0, -1, i32::MIN] {
        assert_eq!(rustify_queue_step(count, 0, 1, 1, 1), -1);
    }
    for index in [-2, 3, i32::MAX] {
        assert_eq!(rustify_queue_step(3, index, 1, 1, 1), -1);
    }
    for mode in [-1, 3, i32::MAX] {
        assert_eq!(rustify_queue_step(3, 0, 1, mode, 0), -1);
    }
    for delta in [-2, 0, 2, i32::MIN] {
        assert_eq!(rustify_queue_step(3, 1, delta, 0, 0), -1);
    }
    assert_eq!(rustify_queue_step(3, -1, -1, 1, 0), -1);
    assert_eq!(rustify_queue_step(3, -1, 1, 2, 1), 0);
    assert_eq!(rustify_queue_step(i32::MAX, i32::MAX-2, 1, 0, 0), i32::MAX-1);
    assert_eq!(rustify_queue_step(i32::MAX, i32::MAX-1, 1, 1, 0), 0);
}

#[test]
fn every_possible_small_context_step_is_either_valid_or_absent() {
    for n in 0..16 {
        for idx in -2..=n+1 {
            for delta in [-1,1] {
                for mode in 0..=2 {
                    for automatic in 0..=1 {
                        let out = rustify_queue_step(n, idx, delta, mode, automatic);
                        assert!(out == -1 || (0..n).contains(&out));
                    }
                }
            }
        }
    }
}

#[test]
fn shuffle_seed_matches_upstream_sequence() {
    let a = rustify_shuffle_next_seed(1);
    let b = rustify_shuffle_next_seed(a);
    assert_eq!(a, 1_082_269_761);
    assert_eq!(b, 1_152_992_998_833_853_505);
    assert_eq!(rustify_shuffle_next_seed(0), 0);
}
