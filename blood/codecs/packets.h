#ifndef REDUX_CODEC_PACKETS_H
#define REDUX_CODEC_PACKETS_H

#include <libavutil/intreadwrite.h>

/* Packet storage is immutable. The Rust owner outlives the decoder. Blood
 * validates the layout and computes the restart position on every seek. */
extern int32_t redux_splitter_validate(const int64_t *, size_t, int64_t);
extern int64_t redux_splitter_seek_mode(const int64_t *, size_t, int32_t, int32_t, int32_t, int64_t, int32_t);

enum { INDEX_WORDS = 10, INDEX_PROBE = 12 };
typedef struct PacketSource {
    const int64_t *rows;
    size_t count, cursor;
    size_t video_start, audio_start;
    int video, audio, restart_audio;
    AVPacket *prefix[INDEX_PROBE];
    int seen, replay, started;
} PacketSource;

static void release_prefix(PacketSource *s) {
    for (int i = 0; i < INDEX_PROBE; ++i) av_packet_free(&s->prefix[i]);
    s->seen = s->replay = 0;
}

static int64_t packet_ticks(int64_t us, const AVStream *st) {
    if (us == AV_NOPTS_VALUE) return AV_NOPTS_VALUE;
    /* ADTS and MPEG audio can use a 28.224 MHz clock. Round through the
     * source sample grid to recover the ticks lost in microsecond storage. */
    const int hz = st->codecpar->sample_rate;
    if (st->codecpar->codec_type == AVMEDIA_TYPE_AUDIO && hz > 0 && hz <= 768000 &&
        st->time_base.den > (int64_t)AV_TIME_BASE * st->time_base.num) {
        AVRational sample_time = { 1, hz };
        return av_rescale_q(av_rescale_q(us, AV_TIME_BASE_Q, sample_time), sample_time, st->time_base);
    }
    return av_rescale_q(us, AV_TIME_BASE_Q, st->time_base);
}

static int packet_matches(const AVStream *st, const int64_t *row, const AVPacket *p) {
    if (row[0] != p->stream_index || row[2] != p->size ||
        (row[6] & 1) != !!(p->flags & AV_PKT_FLAG_KEY) || (p->flags & AV_PKT_FLAG_CORRUPT) ||
        packet_ticks(row[3], st) != p->pts || packet_ticks(row[4], st) != p->dts ||
        packet_ticks(row[5], st) != p->duration ||
        memcmp(p->data, (const void *)(uintptr_t)row[1], p->size)) return 0;
    uint32_t skip = 0, discard = 0;
    for (int i = 0; i < p->side_data_elems; ++i) {
        const AVPacketSideData *extra = &p->side_data[i];
        if (extra->type == AV_PKT_DATA_SKIP_SAMPLES && extra->size >= 10) {
            skip = AV_RL32(extra->data);
            discard = AV_RL32(extra->data + 4);
        } else if (extra->type != AV_PKT_DATA_MPEGTS_STREAM_ID &&
                   extra->type != AV_PKT_DATA_STRINGS_METADATA) {
            /* Preserve all codec configuration changes and unknown side data
             * by keeping the original packet source. */
            return 0;
        }
    }
    return skip == row[7] && discard == row[8];
}

static int try_index(PacketSource *s, AVFormatContext *f, const int64_t *rows, size_t count) {
    if (s->started || s->rows || s->seen || !rows || count == 0 || count > 524288 ||
        !redux_splitter_validate(rows, count * INDEX_WORDS, f->nb_streams)) return 0;
    uint8_t present[1024] = {0};
    for (size_t i = 0; i < count; ++i) present[rows[i*INDEX_WORDS]] = 1;
    for (unsigned i = 0; i < f->nb_streams; ++i) {
        const AVStream *st = f->streams[i];
        enum AVMediaType kind = st->codecpar->codec_type;
        if ((kind == AVMEDIA_TYPE_VIDEO || kind == AVMEDIA_TYPE_AUDIO || kind == AVMEDIA_TYPE_SUBTITLE) &&
                !present[i]) return 0;
        if (present[i] && (st->time_base.num <= 0 || st->time_base.den <= 0)) return 0;
    }
    /* Keep every probe packet until commitment. On mismatch or allocation
     * failure, read_packet replays the exact AVPackets, including side data.
     * This works for formats that cannot rewind to their original first PTS. */
    size_t bytes = 0;
    for (int i = 0; i < INDEX_PROBE; ++i) {
        AVPacket *p = s->prefix[i] = av_packet_alloc();
        if (!p) return 0;
        int r = av_read_frame(f, p);
        if (r == AVERROR_EOF && (size_t)i == count) break;
        if (r < 0) return 0;
        s->seen++;
        if ((size_t)i >= count || (unsigned)p->stream_index >= f->nb_streams ||
            !packet_matches(f->streams[p->stream_index], rows + i*INDEX_WORDS, p)) return 0;
        bytes += p->size;
        if (bytes >= 4*1024*1024 && (size_t)(i+1) < count) break;
    }
    release_prefix(s);
    s->rows = rows;
    s->count = count;
    return 1;
}

static int read_packet(PacketSource *s, AVFormatContext *f, AVPacket *p) {
    s->started = 1;
    if (s->replay < s->seen) {
        AVPacket **original = &s->prefix[s->replay++];
        av_packet_move_ref(p, *original);
        av_packet_free(original);
        return 0;
    }
    if (!s->rows) return av_read_frame(f, p);
    // Interleaved audio or active text can start before the target GOP.
    // Do not submit dependent pictures from the tail of the previous GOP.
    while (s->cursor < s->count) {
        int64_t stream = s->rows[INDEX_WORDS * s->cursor];
        if ((stream == s->video && s->cursor < s->video_start) ||
            (stream == s->audio && s->cursor < s->audio_start)) ++s->cursor;
        else break;
    }
    if (s->cursor >= s->count) return AVERROR_EOF;
    const int64_t *row = s->rows + INDEX_WORDS * s->cursor;
    AVStream *st = f->streams[row[0]];
    int r = av_new_packet(p, (int)row[2]);
    if (r < 0) return r;
    memcpy(p->data, (const void *)(uintptr_t)row[1], p->size);
    p->stream_index = (int)row[0];
    p->pts = packet_ticks(row[3], st);
    p->dts = packet_ticks(row[4], st);
    p->duration = packet_ticks(row[5], st);
    p->pos = row[9];
    if (row[6] & 1) p->flags |= AV_PKT_FLAG_KEY;
    s->restart_audio = !!(row[6] & 2);
    if (row[7] || row[8]) {
        uint8_t *trim = av_packet_new_side_data(p, AV_PKT_DATA_SKIP_SAMPLES, 10);
        if (!trim) { av_packet_unref(p); return AVERROR(ENOMEM); }
        AV_WL32(trim, (uint32_t)row[7]);
        AV_WL32(trim + 4, (uint32_t)row[8]);
        trim[8] = trim[9] = 0;
    }
    ++s->cursor;
    return 0;
}

static int seek_index(PacketSource *s, const int *stream, int64_t target, int mode) {
    int64_t position = redux_splitter_seek_mode(s->rows, s->count * INDEX_WORDS,
                                           stream[0], stream[1], stream[2], target, mode);
    if (position < 0 || (size_t)position >= s->count) return AVERROR(EINVAL);
    s->video = stream[0];
    s->audio = stream[1];
    s->video_start = s->video < 0 ? 0 : (size_t)redux_splitter_seek_mode(
        s->rows, s->count * INDEX_WORDS, s->video, -1, -1, target, mode);
    s->audio_start = s->audio < 0 ? 0 : (size_t)redux_splitter_seek_mode(
        s->rows, s->count * INDEX_WORDS, -1, s->audio, -1, target, mode);
    s->cursor = (size_t)position;
    return 0;
}
#endif
