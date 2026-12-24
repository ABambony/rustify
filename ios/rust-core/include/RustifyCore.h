#ifndef RUSTIFY_IOS_CORE_H
#define RUSTIFY_IOS_CORE_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* No heap handles or borrowed pointers. All calls are reentrant pure
 * functions. Use one value per playback occurrence, including duplicate
 * songs. Reset it to all zeros when that occurrence ends. */
typedef struct RustifyABState {
    uint32_t phase;       /* 0 = off, 1 = A only, 2 = A+B */
    uint32_t reserved;    /* zero */
    uint64_t start_ms;
    uint64_t end_ms;      /* B is exclusive */
} RustifyABState;

uint32_t rustify_core_abi_version(void);
/* action = 0 clear, 1 set start, 2 set end; minimum loop length = 500 ms.
 * An invalid endpoint leaves state unchanged. Zero duration is unknown. */
RustifyABState rustify_ab_apply(RustifyABState state, uint32_t action,
                                uint64_t position_ms, uint64_t duration_ms);
/* UINT64_MAX = no seek. Evaluate EOF with the prior playback intent:
 * at an active segment's EOF, seek and resume before advancing the queue. */
uint64_t rustify_ab_loop_target(RustifyABState state, uint64_t position_ms,
                                uint64_t duration_ms, uint8_t playing, uint8_t finished);
uint64_t rustify_ab_seek_target(RustifyABState state, uint64_t requested_ms);
/* Repeat: 0 = off, 1 = context, 2 = one. Current == -1 starts a nonempty
 * context at index 0 on a forward step. Delta must be 1 or -1.
 * A nonzero automatic flag repeats the track only on natural forward EOF;
 * a manual Next still advances. Returns -1 if finished or invalid input. */
int32_t rustify_queue_step(int32_t count, int32_t current, int32_t delta,
                           int32_t repeat_mode, uint8_t automatic);
uint64_t rustify_shuffle_next_seed(uint64_t seed);

#ifdef __cplusplus
}
#endif
#endif
