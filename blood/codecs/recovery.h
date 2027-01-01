/* Own the refcounted AVPackets used by the Blood recovery state machine.
 * History is allocated only for an opened hardware device. Audio, subtitles,
 * the demux cursor and the current pending packet are never rewound. */
extern int32_t redux_recovery_admit(uint64_t, uint64_t, uint64_t);
extern int32_t redux_recovery_cut(const int64_t *, size_t, int64_t);
extern int32_t redux_recovery_picture(const int64_t *, size_t, uint64_t, int64_t, int32_t);

enum { RECOVERY_CAPACITY = 2048 };

struct VideoHistory {
    AVPacket *packets[RECOVERY_CAPACITY];
    int64_t keys[RECOVERY_CAPACITY];
    int64_t delivered[RECOVERY_CAPACITY];
    size_t count, frames, cursor, verified;
    uint64_t bytes;
    int replay;
};

static void clear_history(Decode *d) {
    struct VideoHistory *q = d->history;
    if (q) {
        for (size_t i=0; i<q->count; ++i) av_packet_free(&q->packets[i]);
        av_freep(&d->history);
    }
    d->history_lost = 0;
}

static void abandon_history(Decode *d) {
    clear_history(d);
    d->history_lost = 1;
}

static uint64_t packet_footprint(const AVPacket *packet) {
    uint64_t bytes = packet->size;
    if (packet->buf && packet->buf->size > bytes) bytes = packet->buf->size;
    for (int i=0; i<packet->side_data_elems; ++i) {
        size_t extra = packet->side_data[i].size;
        if (extra > UINT64_MAX - bytes) return UINT64_MAX;
        bytes += extra;
    }
    return bytes;
}

static void remember_video_input(Decode *d) {
    if (d->history_lost || !d->codec[0]->hw_device_ctx) return;
    if (!d->history) d->history = av_mallocz(sizeof(*d->history));
    struct VideoHistory *q = d->history;
    uint64_t size = packet_footprint(d->packet);
    if (!q || q->count >= RECOVERY_CAPACITY || !redux_recovery_admit(q->count, q->bytes, size)) {
        abandon_history(d);
        return;
    }
    AVPacket *copy = av_packet_clone(d->packet);
    if (!copy) { abandon_history(d); return; }
    q->keys[q->count] = copy->flags & AV_PKT_FLAG_KEY ? copy->pts : AV_NOPTS_VALUE;
    q->packets[q->count++] = copy;
    q->bytes += size;
}

static void remember_video_output(Decode *d, int key, int64_t pts) {
    struct VideoHistory *q = d->history;
    if (!q || q->replay) return;
    int cut = key ? redux_recovery_cut(q->keys, q->count, pts) : 0;
    if (cut > 0 && (size_t)cut < q->count) {
        for (int i=0; i<cut; ++i) {
            q->bytes -= packet_footprint(q->packets[i]);
            av_packet_free(&q->packets[i]);
        }
        q->count -= cut;
        memmove(q->packets, q->packets+cut, q->count*sizeof(q->packets[0]));
        memmove(q->keys, q->keys+cut, q->count*sizeof(q->keys[0]));
        q->frames = 0;
    }
    if (q->frames >= RECOVERY_CAPACITY) { abandon_history(d); return; }
    q->delivered[q->frames++] = pts;
}

/* Reopen one decoder, leaving demux and the other streams untouched. */
int32_t redux_codec_begin_replay(uint64_t h) {
    Decode *d = ctx(h);
    if (!d || d->history_lost || !d->codec[0] || !d->codec[0]->hw_device_ctx ||
        !d->hardware_allowed || interrupted(d)) return 0;
    AVCodecContext *software = NULL;
    int r = open_decoder(d, d->stream[0], 0, &software);
    if (r < 0) return fail(d, "reopen software video decoder", r);
    av_frame_unref(d->frame);
    av_frame_unref(d->software_frame);
    avcodec_free_context(&d->codec[0]);
    d->codec[0] = software;
    d->hardware_active = d->hardware_allowed = 0;
    if (d->history) d->history->replay = 1;
    d->error[0] = 0;
    return 1;
}

/* Called only after the replacement asks for more input. */
int32_t redux_codec_replay_packet(uint64_t h) {
    Decode *d = ctx(h);
    struct VideoHistory *q = d->history;
    if (!q || !q->replay || q->cursor == q->count) return 0;
    if (interrupted(d)) return fail(d, "video recovery", AVERROR_EXIT);
    int r = avcodec_send_packet(d->codec[0], q->packets[q->cursor]);
    if (r < 0) return fail(d, "replay video packet", r);
    av_packet_free(&q->packets[q->cursor++]);
    return 1;
}

static int replayed_frame(Decode *d, int eof) {
    struct VideoHistory *q = d->history;
    if (!q || !q->replay) return 0;
    int r = redux_recovery_picture(q->delivered, q->frames, q->verified,
                                   eof ? AV_NOPTS_VALUE : d->frame->best_effort_timestamp, eof);
    if (r < 0 || (eof && q->cursor != q->count))
        return fail(d, "software video recovery changed frame timing", AVERROR_INVALIDDATA);
    q->verified += r;
    if (q->verified == q->frames && q->cursor == q->count) clear_history(d);
    return r;
}
