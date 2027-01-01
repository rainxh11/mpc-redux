#ifndef REDUX_ICY_CLOCK_H
#define REDUX_ICY_CLOCK_H
#include <stddef.h>
#include <stdint.h>

/* Raw HTTP entity bytes must still contain ICY length/payload blocks. */
extern uint32_t redux_icy_init(uint64_t, uint64_t *, size_t);
extern uint32_t redux_icy_step_positioned(const uint8_t *, size_t, uint8_t *, size_t,
                                          uint8_t *, size_t, uint64_t *, size_t,
                                          uint64_t *, size_t);
extern uint32_t redux_icy_finish(const uint64_t *, size_t);
extern uint32_t redux_icy_packet_boundary(uint64_t, uint64_t, uint64_t,
                                          uint64_t, uint32_t, uint64_t);

typedef struct ReduxIcyClock {
    uint64_t state[6];
    uint8_t block[4080];
} ReduxIcyClock;

static uint32_t redux_icy_clock_init(ReduxIcyClock *c, uint64_t interval) {
    if (!c) return 0;
    for (size_t i = 0; i < 6; ++i) c->state[i] = 0;
    return redux_icy_init(interval, c->state, 6);
}

/* counts: raw consumed, audio output bytes, complete metadata bytes,
 * stripped-audio offset. Return 2 only after an entire block arrives. Copy
 * block[0..counts[2]] before the next step; zero-size blocks are valid.
 * Audio destination must be large enough for input_len bytes. */
static uint32_t redux_icy_clock_step(ReduxIcyClock *c, const uint8_t *input,
                                     size_t input_len, uint8_t *audio,
                                     size_t audio_len, uint64_t counts[4]) {
    if (!c || !counts || (input_len && !input) || audio_len < input_len ||
        (audio_len && !audio)) return 0;
    return redux_icy_step_positioned(input, input_len, audio, audio_len,
                                     c->block, sizeof(c->block), c->state, 6,
                                     counts, 4);
}
#endif
