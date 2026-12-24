#include "RustifyCore.h"
#include <assert.h>
#include <stddef.h>
#include <stdio.h>

/* Compile as a real, independent client of the exported symbols. */
_Static_assert(sizeof(RustifyABState) == 24, "ABI size mismatch");
_Static_assert(offsetof(RustifyABState, start_ms) == 8, "ABI offset mismatch");
_Static_assert(offsetof(RustifyABState, end_ms) == 16, "ABI offset mismatch");

int main(void) {
    assert(rustify_core_abi_version() == 1);
    RustifyABState s = {0};
    s = rustify_ab_apply(s, 1, 200, 2000);
    assert(s.phase == 1 && s.start_ms == 200 && s.reserved == 0);
    s = rustify_ab_apply(s, 2, 1200, 2000);
    assert(s.phase == 2 && s.end_ms == 1200);
    assert(rustify_ab_loop_target(s, 1200, 2000, 1, 0) == 200);
    assert(rustify_ab_loop_target(s, 300, 2000, 0, 1) == UINT64_MAX);
    assert(rustify_ab_seek_target(s, 1500) == 200);
    s = rustify_ab_apply(s, 0, 0, 0);
    assert(s.phase == 0 && s.start_ms == 0 && s.end_ms == 0);
    assert(rustify_queue_step(2, 0, 1, 0, 0) == 1);
    assert(rustify_queue_step(2, 1, 1, 0, 1) == -1);
    assert(rustify_queue_step(2, 1, 1, 1, 1) == 0);
    assert(rustify_shuffle_next_seed(UINT64_C(1)) == UINT64_C(1082269761));
    puts("RustifyCore: C ABI smoke passed");
    return 0;
}
