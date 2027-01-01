#ifndef REDUX_ICY_AVIO_H
#define REDUX_ICY_AVIO_H
#include "icy_clock.h"
#include <errno.h>
#include <string.h>
#include <libavutil/error.h>

extern uint32_t redux_icy_queue_policy(uint64_t, uint64_t, uint32_t);

enum { REDUX_ICY_QUEUE_CAP = 64, REDUX_ICY_RAW_CAP = 4096 };
typedef int (*ReduxIcyRawRead)(void *opaque, uint8_t *out, int capacity);
typedef struct ReduxIcyEvent {
    uint64_t boundary;
    uint32_t length;
    uint32_t alignment; /* 2 exact packet start; 3 later full packet */
    uint8_t bytes[4080];
} ReduxIcyEvent;
typedef struct ReduxIcyAvio {
    ReduxIcyClock clock;
    ReduxIcyRawRead read;
    void *opaque;
    ReduxIcyEvent queue[REDUX_ICY_QUEUE_CAP];
    size_t head, count;
    uint8_t raw[REDUX_ICY_RAW_CAP];
    size_t raw_at, raw_len;
    uint64_t dropped;
    uint64_t blocked_at;
    uint32_t blocked_len, blocked, policy, eof;
    uint64_t previous_end, packet_pos, packet_size;
    uint32_t seen, packet_active;
} ReduxIcyAvio;

/* This object is large; allocate it on the heap. policy 0 preserves every
 * event (EAGAIN when full), policy 1 explicitly drops oldest on overflow. */
static inline int redux_icy_avio_init(ReduxIcyAvio *s, ReduxIcyRawRead read,
                                      void *opaque, uint32_t interval, uint32_t policy) {
    if (!s || !read || policy > 1) return AVERROR(EINVAL);
    memset(s, 0, sizeof(*s));
    if (!redux_icy_clock_init(&s->clock, interval)) return AVERROR(EINVAL);
    s->read=read; s->opaque=opaque; s->policy=policy;
    return 0;
}
static inline void redux_icy_avio_store(ReduxIcyAvio *s, uint64_t offset,
                                        const uint8_t *bytes, uint32_t len) {
    size_t index=(s->head+s->count)%REDUX_ICY_QUEUE_CAP;
    s->queue[index].boundary=offset; s->queue[index].length=len;
    s->queue[index].alignment=0;
    if (len) memcpy(s->queue[index].bytes,bytes,len);
    ++s->count;
}
static inline void redux_icy_avio_resume(ReduxIcyAvio *s) {
    if (s->blocked && s->count<REDUX_ICY_QUEUE_CAP) {
        redux_icy_avio_store(s,s->blocked_at,s->clock.block,s->blocked_len);
        s->blocked=0;
    }
}
/* FFmpeg read_packet callback. Reader returns >0 bytes, 0 EOF, or a
 * negative FFmpeg AVERROR. Its buffers and opaque state outlive the AVIO. */
static inline int redux_icy_avio_read(void *opaque, uint8_t *out, int size) {
    ReduxIcyAvio *s=(ReduxIcyAvio *)opaque;
    if (!s || !out || size<=0 || !s->read) return AVERROR(EINVAL);
    redux_icy_avio_resume(s);
    if (s->blocked) return AVERROR(EAGAIN);
    if (s->eof) return AVERROR_EOF;
    size_t budget=65536;
    while (budget) {
        if (s->raw_at==s->raw_len) {
            int n=s->read(s->opaque,s->raw,REDUX_ICY_RAW_CAP);
            if (n<0) return n;
            if (n>REDUX_ICY_RAW_CAP) return AVERROR(EIO);
            if (!n) {
                if (redux_icy_finish(s->clock.state,6)!=1) return AVERROR_INVALIDDATA;
                s->eof=1; return AVERROR_EOF;
            }
            s->raw_at=0; s->raw_len=(size_t)n;
        }
        size_t take=s->raw_len-s->raw_at;
        if (take>(size_t)size) take=(size_t)size;
        if (take>budget) take=budget;
        uint64_t counts[4]={0};
        uint32_t status=redux_icy_clock_step(&s->clock,s->raw+s->raw_at,take,out,(size_t)size,counts);
        if ((status!=1 && status!=2) || !counts[0] || counts[0]>take ||
            counts[1]>(uint64_t)size || counts[2]>4080) return AVERROR_INVALIDDATA;
        s->raw_at+=(size_t)counts[0]; budget-=(size_t)counts[0];
        if (status==2 && counts[2]) {
            uint32_t decision=redux_icy_queue_policy(s->count,REDUX_ICY_QUEUE_CAP,s->policy);
            if (decision==2) {s->head=(s->head+1)%REDUX_ICY_QUEUE_CAP;--s->count;if (s->dropped!=UINT64_MAX) ++s->dropped;}
            else if (decision==3) {s->blocked=1;s->blocked_at=counts[3];s->blocked_len=(uint32_t)counts[2];}
            else if (decision!=1) return AVERROR_INVALIDDATA;
            if (!s->blocked) redux_icy_avio_store(s,counts[3],s->clock.block,(uint32_t)counts[2]);
        }
        if (counts[1]) return (int)counts[1];
        if (s->blocked) return AVERROR(EAGAIN);
    }
    return AVERROR(EAGAIN);
}
static inline int64_t redux_icy_avio_seek(void *opaque, int64_t offset, int whence) {
    (void)opaque; (void)offset; (void)whence; return AVERROR(ENOSYS);
}
/* Packet positions must be independently proven stripped-byte offsets.
 * Drain every ready event with next(), then end() before another begin(). */
static inline int redux_icy_avio_packet_begin(ReduxIcyAvio *s, int64_t pos, int size) {
    if (!s || s->packet_active || pos<0 || size<=0) return AVERROR(EINVAL);
    uint64_t tail=s->count?s->queue[(s->head+s->count-1)%REDUX_ICY_QUEUE_CAP].boundary:0;
    if (!redux_icy_packet_boundary(tail,(uint64_t)pos,(uint64_t)size,s->previous_end,s->seen,s->clock.state[5])) return AVERROR_INVALIDDATA;
    s->packet_pos=(uint64_t)pos; s->packet_size=(uint64_t)size; s->packet_active=1;
    return 0;
}
static inline int redux_icy_avio_packet_next(ReduxIcyAvio *s, ReduxIcyEvent *out) {
    if (!s || !out || !s->packet_active) return AVERROR(EINVAL);
    if (!s->count) return 0;
    ReduxIcyEvent *event=&s->queue[s->head];
    uint32_t relation=redux_icy_packet_boundary(event->boundary,s->packet_pos,s->packet_size,s->previous_end,s->seen,s->clock.state[5]);
    if (!relation) return AVERROR_INVALIDDATA;
    if (relation==1) return 0;
    *out=*event; out->alignment=relation;
    s->head=(s->head+1)%REDUX_ICY_QUEUE_CAP; --s->count;
    redux_icy_avio_resume(s);
    return 1;
}
static inline int redux_icy_avio_packet_end(ReduxIcyAvio *s) {
    if (!s || !s->packet_active) return AVERROR(EINVAL);
    if (s->count && s->queue[s->head].boundary<=s->packet_pos) return AVERROR(EAGAIN);
    s->previous_end=s->packet_pos+s->packet_size;s->seen=1;s->packet_active=0;
    return 0;
}
#endif
