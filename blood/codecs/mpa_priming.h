#ifndef REDUX_CODEC_MPA_PRIMING_H
#define REDUX_CODEC_MPA_PRIMING_H

/* Blood chooses a bounded count of initial MP3 packets. The adapter only
 * feeds them into a private replacement codec; no priming PCM reaches output. */
extern int32_t redux_demux_mpa_prime_plan(const int64_t *, size_t, int32_t,
                                          uint64_t, uint64_t, uint64_t);

static int mpa_prepare_seek(Decode *d, AVCodecContext **out) {
    *out = NULL;
    if (!d || !d->source.rows || d->format->nb_streams != 1 ||
        d->stream[1] != 0 || !d->codec[1] || d->codec[1]->codec_id != AV_CODEC_ID_MP3)
        return 0;
    AVStream *stream = d->format->streams[0];
    if (stream->codecpar->sample_rate <= 0 || stream->codecpar->initial_padding <= 0 ||
        d->source.audio_start == 0 || d->source.rows[0] != 0 ||
        d->source.rows[7] != stream->codecpar->initial_padding || d->source.rows[8])
        return 0;
    int32_t n = redux_demux_mpa_prime_plan(d->source.rows, d->source.count * INDEX_WORDS,
        0, d->source.audio_start, (uint64_t)stream->codecpar->sample_rate,
        (uint64_t)stream->codecpar->initial_padding);
    if (!n) return AVERROR_INVALIDDATA;
    AVCodecContext *codec = NULL;
    int error = open_decoder(d, 0, 0, &codec);
    if (error < 0) return error;
    if (n < 0) {
        d->source.cursor = d->source.audio_start = 0;
        *out = codec;
        return 1;
    }
    AVPacket *packet = av_packet_alloc();
    AVFrame *frame = av_frame_alloc();
    int got = 0;
    if (!packet || !frame) error = AVERROR(ENOMEM);
    for (int32_t i = 0; error >= 0 && i < n; ++i) {
        const int64_t *row = d->source.rows + i * INDEX_WORDS;
        if (interrupted(d)) { error = AVERROR_EXIT; break; }
        error = av_new_packet(packet, (int)row[2]);
        if (error < 0) break;
        memcpy(packet->data, (const void *)(uintptr_t)row[1], (size_t)row[2]);
        packet->pts = packet_ticks(row[3], stream);
        packet->dts = packet_ticks(row[4], stream);
        packet->duration = packet_ticks(row[5], stream);
        if (row[7] || row[8]) {
            uint8_t *side = av_packet_new_side_data(packet, AV_PKT_DATA_SKIP_SAMPLES, 10);
            if (!side) { error = AVERROR(ENOMEM); break; }
            AV_WL32(side, (uint32_t)row[7]);
            AV_WL32(side + 4, (uint32_t)row[8]);
            side[8] = side[9] = 0;
        }
        error = avcodec_send_packet(codec, packet);
        av_packet_unref(packet);
        if (error < 0) break;
        while ((error = avcodec_receive_frame(codec, frame)) == 0) {
            if (frame->nb_samples > 0) got = 1;
            av_frame_unref(frame);
        }
        if (error == AVERROR(EAGAIN) || error == AVERROR_EOF) error = 0;
    }
    av_frame_free(&frame);
    av_packet_free(&packet);
    if (error < 0 || !got) {
        avcodec_free_context(&codec);
        return error < 0 ? error : AVERROR_INVALIDDATA;
    }
    avcodec_flush_buffers(codec);
    *out = codec;
    return 1;
}
#endif
