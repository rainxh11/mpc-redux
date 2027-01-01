/* AVIO transport glue. Metadata admission, packet-boundary decisions,
 * title parsing and the presentation clock all live in Blood. */
#ifndef REDUX_RADIO_H
#define REDUX_RADIO_H
#include "icy_avio.h"

typedef struct RadioInput {
    ReduxIcyAvio io;
    uint8_t previous[4080];
    size_t previous_len;
    AVBufferRef *active, *presented;
} RadioInput;

static void free_radio(RadioInput *s) {
    if (!s) return;
    av_buffer_unref(&s->active);
    av_buffer_unref(&s->presented);
    free(s);
}

/* The HTTP protocol returns stripped bytes. Each partial read drains at
 * most one underlying buffer. The metadata option is captured immediately
 * after that read, before another refill can replace it during probing. */
static int radio_network_read(void *opaque, uint8_t *out, int size) {
    Decode *d = opaque;
    RadioInput *s = d->radio;
    if (interrupted(d)) return AVERROR_EXIT;
    int n = avio_read_partial(d->network_io, out, size);
    if (interrupted(d)) return AVERROR_EXIT;
    if (n <= 0) return n < 0 ? n : AVERROR_EOF;
    ReduxIcyAvio *q = &s->io;
    uint64_t at = q->clock.state[5];
    if (at > UINT64_MAX - (uint64_t)n) return AVERROR_INVALIDDATA;
    q->clock.state[5] += (uint64_t)n;
    uint8_t *value = NULL;
    int error = av_opt_get(d->network_io, "icy_metadata_packet", AV_OPT_SEARCH_CHILDREN, &value);
    size_t len = error >= 0 && value ? strnlen((const char *)value, sizeof(s->previous)+1) : 0;
    if (len > 0 && len <= sizeof(s->previous) &&
        (len != s->previous_len || memcmp(value, s->previous, len))) {
        uint32_t decision = redux_icy_queue_policy(q->count, REDUX_ICY_QUEUE_CAP, 1);
        if (decision == 2) {
            q->head = (q->head+1) % REDUX_ICY_QUEUE_CAP;
            --q->count;
            if (q->dropped != UINT64_MAX) ++q->dropped;
        } else if (decision != 1) {
            av_free(value);
            return AVERROR_INVALIDDATA;
        }
        redux_icy_avio_store(q, at, value, (uint32_t)len);
        memcpy(s->previous, value, len);
        s->previous_len = len;
    }
    av_free(value);
    return n;
}

static int open_network_input(Decode *d, const char *url, const AVDictionary *options, int station) {
    AVDictionary *net = NULL;
    int r = av_dict_copy(&net, options, 0);
    if (r >= 0) r = avio_open2(&d->network_io, url, AVIO_FLAG_READ,
                               &d->format->interrupt_callback, &net);
    av_dict_free(&net);
    if (r < 0) return r;
    d->format->flags |= AVFMT_FLAG_CUSTOM_IO;
    d->format->pb = d->network_io;
    uint8_t *headers = NULL;
    r = av_opt_get(d->network_io, "icy_metadata_headers", AV_OPT_SEARCH_CHILDREN, &headers);
    int radio = station || (r >= 0 && headers && headers[0] && !d->network_io->seekable);
    av_free(headers);
    if (!radio) return 0;
    d->radio = calloc(1, sizeof(*d->radio));
    if (!d->radio) return AVERROR(ENOMEM);
    uint8_t *buf = av_malloc(32768);
    if (!buf) return AVERROR(ENOMEM);
    d->custom_io = avio_alloc_context(buf, 32768, 0, d, radio_network_read, NULL, NULL);
    if (!d->custom_io) { av_free(buf); return AVERROR(ENOMEM); }
    d->format->pb = d->custom_io;
    return 0;
}

/* Only bare MPEG audio / ADTS have the required byte-position contract.
 * Attach the effective metadata to the packet. COPY_OPAQUE makes it follow
 * the corresponding decoded frame, including a decoder's delayed output. */
static int radio_attach_packet(Decode *d) {
    RadioInput *s = d->radio;
    AVPacket *packet = d->packet;
    const char *format = d->format->iformat ? d->format->iformat->name : NULL;
    if (!s || !format || (strcmp(format, "mp3") && strcmp(format, "aac"))) return 0;
    if (packet->opaque_ref) return AVERROR_INVALIDDATA;
    ReduxIcyAvio *q = &s->io;
    if (redux_icy_avio_packet_begin(q, packet->pos, packet->size) < 0) return 0;
    ReduxIcyEvent event;
    int r;
    while ((r = redux_icy_avio_packet_next(q, &event)) == 1) {
        AVBufferRef *block = av_buffer_alloc(event.length);
        if (!block) return AVERROR(ENOMEM);
        memcpy(block->data, event.bytes, event.length);
        av_buffer_unref(&s->active);
        s->active = block;
    }
    if (r < 0 || redux_icy_avio_packet_end(q) < 0) return AVERROR_INVALIDDATA;
    if (s->active) {
        packet->opaque_ref = av_buffer_ref(s->active);
        if (!packet->opaque_ref) return AVERROR(ENOMEM);
    }
    return 0;
}
static int radio_frame(Decode *d, const AVFrame *frame) {
    if (!d->radio || !frame->opaque_ref) return 0;
    if (d->radio->presented && d->radio->presented->data == frame->opaque_ref->data) return 0;
    return av_buffer_replace(&d->radio->presented, frame->opaque_ref);
}
#endif
