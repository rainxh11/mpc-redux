/* The format context here only owns AVStream/AVCodecParameters. No file,
 * AVIO, stream probing, parser or libavformat packet reader is opened.
 * The Rust caller holds packet storage until after redux_codec_close. */
#include <libavcodec/codec_desc.h>

extern int32_t redux_direct_plan(const int64_t *, size_t, const int64_t *, size_t,
                                 int64_t, int64_t, int64_t *, size_t);

extern int64_t redux_picture_mpeg_clock(int64_t *, size_t, int64_t, int64_t);
extern int64_t redux_direct_frame_time(int64_t, int64_t, int64_t, int64_t);

enum { STREAM_WORDS = 25 };

static int direct_stream(AVFormatContext *format, const int64_t *row) {
    static const enum AVMediaType types[] = { AVMEDIA_TYPE_UNKNOWN, AVMEDIA_TYPE_VIDEO,
        AVMEDIA_TYPE_AUDIO, AVMEDIA_TYPE_SUBTITLE };
    const AVCodecDescriptor *desc = avcodec_descriptor_get_by_name((const char *)(uintptr_t)row[1]);
    if (!desc || row[0] < 1 || row[0] > 3 || desc->type != types[row[0]]) return AVERROR_INVALIDDATA;
    for (int j = 6; j <= 9; ++j) if (row[j] < 0 || row[j] > INT_MAX) return AVERROR_INVALIDDATA;
    AVStream *s = avformat_new_stream(format, NULL);
    if (!s) return AVERROR(ENOMEM);
    AVCodecParameters *p = s->codecpar;
    p->codec_type = desc->type;
    p->codec_id = desc->id;
    if (row[3]) {
        p->extradata = av_mallocz((size_t)row[3] + AV_INPUT_BUFFER_PADDING_SIZE);
        if (!p->extradata) return AVERROR(ENOMEM);
        p->extradata_size = (int)row[3];
        memcpy(p->extradata, (const uint8_t *)(uintptr_t)row[2], p->extradata_size);
    }
    p->width = (int)row[4];
    p->height = (int)row[5];
    if (row[6] > 0 && row[7] > 0)
        p->framerate = s->avg_frame_rate = s->r_frame_rate = (AVRational){(int)row[6], (int)row[7]};
    if (row[8] > 0 && row[9] > 0)
        p->sample_aspect_ratio = s->sample_aspect_ratio = (AVRational){(int)row[8], (int)row[9]};
    p->sample_rate = (int)row[10];
    int channels = (int)row[11];
    if (row[12]) {
        if (av_channel_layout_from_mask(&p->ch_layout, (uint64_t)row[12]) < 0 ||
            channels != p->ch_layout.nb_channels) return AVERROR_INVALIDDATA;
    } else if (channels) av_channel_layout_default(&p->ch_layout, channels);
    p->bits_per_coded_sample = (int)row[13];
    p->block_align = (int)row[14];
    if (!p->block_align && channels && av_get_bits_per_sample(p->codec_id) > 0)
        p->block_align = channels * ((av_get_bits_per_sample(p->codec_id) + 7)/8);
    p->initial_padding = (int)row[15];
    p->bit_rate = row[16];
    p->codec_tag = (uint32_t)row[17];
    s->time_base = (AVRational){ (int)row[18], (int)row[19] };
    if (!s->time_base.num) s->time_base = p->sample_rate > 0 ? (AVRational){1, p->sample_rate} : AV_TIME_BASE_Q;
    if (row[20] && av_dict_set(&s->metadata, "language", (const char *)(uintptr_t)row[20], 0) < 0)
        return AVERROR(ENOMEM);
    if (row[21] && av_dict_set(&s->metadata, "title", (const char *)(uintptr_t)row[21], 0) < 0)
        return AVERROR(ENOMEM);
    s->disposition = (row[22] ? AV_DISPOSITION_DEFAULT : 0) | (row[23] ? AV_DISPOSITION_FORCED : 0);
    s->id = (int)row[24];
    return 0;
}

/* An ADTS header can describe only the AAC core. Validate the output layout
 * before accepting the stream so implicit SBR/PS can use the probe path. */
static int check_aac_parameters(Decode *d) {
    if (!d->codec[1] || d->codec[1]->codec_id != AV_CODEC_ID_AAC) return 0;
    const AVCodecParameters *p = d->format->streams[d->stream[1]]->codecpar;
    AVCodecContext *probe = NULL;
    int result = open_decoder(d, d->stream[1], 0, &probe);
    if (result < 0) return result;
    result = AVERROR_INVALIDDATA;
    for (int i = 0; i < 16 && !interrupted(d); ++i) {
        av_packet_unref(d->packet);
        if (read_packet(&d->source, d->format, d->packet) < 0) break;
        if (d->packet->stream_index != d->stream[1]) continue;
        if (avcodec_send_packet(probe, d->packet) < 0) break;
        int r = avcodec_receive_frame(probe, d->frame);
        if (r == AVERROR(EAGAIN)) continue;
        if (r == 0 && d->frame->sample_rate == p->sample_rate &&
            d->frame->ch_layout.nb_channels == p->ch_layout.nb_channels) result = 0;
        break;
    }
    av_packet_unref(d->packet);
    av_frame_unref(d->frame);
    avcodec_free_context(&probe);
    d->source.cursor = d->source.started = 0;
    return result;
}

/* APE's checksum covers decoded PCM, so validate every admitted packet before
 * committing direct open. Keep the real decoder untouched and rewind rows. */
static int check_ape_parameters(Decode *d) {
    if (!d->codec[1] || d->codec[1]->codec_id != AV_CODEC_ID_APE) return 0;
    if (d->format->nb_streams != 1 || d->source.count == 0 || d->source.count > 4)
        return AVERROR_INVALIDDATA;
    AVCodecContext *probe = NULL;
    int result = open_decoder(d, d->stream[1], 0, &probe);
    if (result < 0) return result;
    uint64_t total = 0;
    for (size_t i=0; i<d->source.count; ++i) {
        if (interrupted(d)) { result = AVERROR_EXIT; goto done; }
        av_packet_unref(d->packet);
        if (read_packet(&d->source,d->format,d->packet) < 0 || d->packet->stream_index != d->stream[1] || d->packet->size < 8) {
            result = AVERROR_INVALIDDATA; goto done;
        }
        uint32_t expected = AV_RL32(d->packet->data);
        if (!expected || expected > 294912 || (total += expected) > 1179648) { result = AVERROR_INVALIDDATA; goto done; }
        result = avcodec_send_packet(probe,d->packet);
        if (result < 0) goto done;
        uint64_t decoded = 0;
        while ((result = avcodec_receive_frame(probe,d->frame)) >= 0) {
            if (interrupted(d) || d->frame->nb_samples <= 0 || (decoded += d->frame->nb_samples) > expected) {
                result = interrupted(d) ? AVERROR_EXIT : AVERROR_INVALIDDATA; goto done;
            }
            av_frame_unref(d->frame);
        }
        if (result != AVERROR(EAGAIN) || decoded != expected) { result = AVERROR_INVALIDDATA; goto done; }
    }
    result = 0;
done:
    av_packet_unref(d->packet);
    av_frame_unref(d->frame);
    avcodec_free_context(&probe);
    d->source.cursor = d->source.started = 0;
    return result;
}

uint64_t redux_codec_open_indexed(uint64_t params, uint64_t cancel) {
    const int64_t *in = (const int64_t *)(uintptr_t)params;
    open_error[0] = 0;
    if (!in || !in[0] || in[1] <= 0 || in[1] > 256 ||
        !in[2] || in[3] <= 0 || in[3] > 524288 || redux_codec_cancelled(cancel)) return 0;
    const int64_t *streams = (const int64_t *)(uintptr_t)in[0];
    const int64_t *packets = (const int64_t *)(uintptr_t)in[2];
    int64_t plan[6];
    if (redux_direct_plan(streams, in[1] * STREAM_WORDS, packets, in[3] * INDEX_WORDS,
                          in[4], in[5], plan, 6) != 1) {
        snprintf(open_error, sizeof(open_error), "invalid Blood packet or stream layout");
        return 0;
    }
    Decode *d = calloc(1, sizeof(*d));
    if (!d) return 0;
    d->cancel = (DecodeCancel *)(uintptr_t)cancel;
    atomic_init(&d->deadline, 0);
    atomic_init(&d->aac_replay_progress, 0);
    arm_io(d);
    d->format = avformat_alloc_context();
    if (!d->format) { fail(d, "allocate stream metadata", AVERROR(ENOMEM)); goto bad; }
    d->format->start_time = plan[3];
    d->format->duration = plan[4];
    d->untimed_video = plan[5] != 0;
    for (int i = 0; i < in[1]; ++i) {
        if (interrupted(d)) { fail(d, "open cancelled", AVERROR_EXIT); goto bad; }
        int error = direct_stream(d->format, streams + STREAM_WORDS * i);
        if (error < 0) { fail(d, "stream configuration", error); goto bad; }
    }
    d->source.rows = packets;
    d->source.count = (size_t)in[3];
    if (in[6] > 0 && in[6] <= UINT16_MAX) {
        AVProgram *service = av_new_program(d->format, (int)in[6]);
        if (!service) { fail(d, "allocate service", AVERROR(ENOMEM)); goto bad; }
        service->program_num = (int)in[6];
        for (unsigned i=0; i<d->format->nb_streams; ++i)
            av_program_add_stream_index(d->format, service->id, i);
        if (service->nb_stream_indexes != d->format->nb_streams) {
            fail(d, "incomplete service", AVERROR(ENOMEM)); goto bad;
        }
    }
    if (open_streams(d, 0, 1, plan) < 0) goto bad;
    int checked = check_aac_parameters(d);
    if (checked < 0) { fail(d, "validate AAC format", checked); goto bad; }
    checked = check_ape_parameters(d);
    if (checked < 0) { fail(d, "validate APE frames", checked); goto bad; }
    return (uint64_t)(uintptr_t)d;
bad:
    snprintf(open_error, sizeof(open_error), "%s", d->error);
    redux_codec_close((uint64_t)(uintptr_t)d);
    return 0;
}

int32_t redux_codec_mark_direct_mp4(uint64_t handle) {
    Decode *d=ctx(handle);
    if (!d || !d->source.rows || d->format->iformat || d->source.started) return 0;
    d->direct_mp4=1;
    return 1;
}
