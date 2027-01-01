/* Bind the selected AVStream and packet buffers to the Blood audio decoders.
 * A successful frame takes the same channel mixer and resampler as other codecs. */
extern int32_t redux_unpack_route(const uint8_t *, size_t, int32_t, int32_t, int32_t,
                                   int32_t, const uint8_t *, size_t);
extern int32_t redux_unpack_count(const uint8_t *, size_t, int32_t, int32_t, int32_t,
                                   int32_t, const uint8_t *, size_t,
                                   const uint8_t *, size_t, int64_t);
extern int32_t redux_unpack_probe_row(int32_t, int32_t, int32_t, int32_t, int32_t,
    const int64_t *, size_t, const uint8_t *, size_t, int32_t, uint64_t, int32_t *, size_t);
extern int32_t redux_unpack_probe_finish(int32_t, int32_t);
extern int32_t redux_unpack_ima4_prime(int32_t, int64_t, const uint8_t *, size_t, int32_t *, size_t, float *, size_t);
extern int32_t redux_unpack_capacity_ok(int32_t, int32_t);
extern int32_t redux_unpack_trim(int32_t, int32_t, int32_t, const uint8_t *, size_t);
extern int32_t redux_unpack_seek_eligible(int32_t, const int64_t *, size_t);
extern int32_t redux_unpack_source_allowed(int32_t, int32_t);
extern int32_t redux_unpack_block(int32_t, const uint8_t *, size_t, int32_t, int32_t, int32_t,
    int32_t, const uint8_t *, size_t, const uint8_t *, size_t, int64_t, int64_t,
    int32_t *, size_t, float *, size_t);

extern int32_t redux_pcm_dvd_reset(int32_t *, size_t);
extern int32_t redux_pcm_dvd_stream_count(int32_t, int32_t, int32_t, const uint8_t *, size_t, const int32_t *, size_t);
extern int32_t redux_pcm_dvd_prime(int32_t, int32_t, int32_t, const uint8_t *, size_t, int32_t *, size_t);
extern uint32_t redux_adpcm_ima4_reset(int32_t *, size_t);

static void reset_audio_unpack(Decode *d) {
    d->unpack_pending = d->unpack_end = 0;
    if (d->unpack == 6) redux_adpcm_ima4_reset(d->ima4_state, 4);
    if (d->unpack == 5) redux_pcm_dvd_reset(d->ima4_state, 4);
}

// Restore IMA4 predictor at the selected indexed audio packet. The index
// and packet bytes were preflighted when route 6 was selected.
extern int64_t redux_ima4_prime_start(const int64_t *, size_t, uint64_t, int32_t);
static int prime_ima4_seek(Decode *d) {
    if (d->unpack == 5 && d->source.rows) {
        const size_t end = d->source.audio_start;
        if (end > d->source.count || d->stream[1] < 0) return AVERROR_INVALIDDATA;
        const AVCodecParameters *p = d->format->streams[d->stream[1]]->codecpar;
        for (size_t i = 0; i < end; ++i) {
            if (interrupted(d)) return AVERROR_EXIT;
            const int64_t *row = d->source.rows + i * INDEX_WORDS;
            if (row[0] != d->stream[1]) continue;
            if (!row[1] || row[2] <= 0 || row[2] > 16 * 1024 * 1024) return AVERROR_INVALIDDATA;
            if (!redux_pcm_dvd_prime(p->bits_per_coded_sample, p->ch_layout.nb_channels,
                    p->sample_rate, (const uint8_t *)(uintptr_t)row[1], (size_t)row[2],
                    d->ima4_state, 4)) return AVERROR_INVALIDDATA;
        }
        return 0;
    }
    if (d->unpack != 6 || !d->source.rows) return 0;
    const size_t end = d->source.audio_start;
    if (end > d->source.count || d->stream[1] < 0) return AVERROR_INVALIDDATA;
    const int64_t start = redux_ima4_prime_start(d->source.rows, d->source.count * INDEX_WORDS,
                                                  end, d->stream[1]);
    if (start < 0 || (uint64_t)start > end) return AVERROR_INVALIDDATA;
    int channels = d->format->streams[d->stream[1]]->codecpar->ch_layout.nb_channels;
    float discard[128];
    for (size_t i = (size_t)start; i < end; ++i) {
        if (interrupted(d)) return AVERROR_EXIT;
        const int64_t *row = d->source.rows + i * INDEX_WORDS;
        if (row[0] != d->stream[1]) continue;
        // Guard the foreign pointer and bounded slice before entering Blood.
        if (!row[1] || row[2] <= 0 || row[2] > 68) return AVERROR_INVALIDDATA;
        if (!redux_unpack_ima4_prime(channels, row[6], (const uint8_t *)(uintptr_t)row[1],
                                     (size_t)row[2], d->ima4_state, 4, discard, 128)) return AVERROR_INVALIDDATA;
    }
    return 0;
}


extern int64_t redux_flac_seek_index(const int64_t *, size_t, int32_t, int64_t, int64_t *, size_t);
extern int64_t redux_flac_resampled_seek_index(const int64_t *, size_t, int32_t, int64_t, int64_t *, size_t);

extern int32_t redux_adpcm_sample_count(const uint8_t *, size_t, int32_t, int32_t, const uint8_t *, size_t, const uint8_t *, size_t);
extern int64_t redux_adpcm_wav_seek_index(const int64_t *, size_t, int32_t, int32_t, int64_t, int64_t *, size_t);
extern int64_t redux_wavpack_seek_index(const int64_t *, size_t, int64_t, int64_t *, size_t);
extern int32_t redux_aac_seek_row(const int64_t *, size_t, int32_t, int64_t *, size_t);
extern int32_t redux_aac_seek_plan(int32_t,int32_t,int32_t,int32_t,int64_t,int64_t,size_t,int64_t *,size_t);
extern int64_t redux_aac_replay_advance(int64_t,int64_t);

/* Return the first audio row only for an explicitly marked MP4 with a
 * contiguous, zero-origin AAC clock. Check cancellation between rows. */
static int64_t mp4_aac_seek_start(Decode *d, int64_t ms, int64_t trim[5], int64_t *limit) {
    if (!d->direct_mp4 || !d->source.rows || d->format->iformat || d->stream[1]<0 ||
        d->format->start_time!=0 || !d->codec[1] || d->codec[1]->codec_id!=AV_CODEC_ID_AAC) return -1;
    const AVStream *s=d->format->streams[d->stream[1]];
    const int rate=s->codecpar->sample_rate;
    int64_t proposed[5]={0};
    if (!redux_aac_seek_plan(rate,s->codecpar->ch_layout.nb_channels,s->time_base.num,s->time_base.den,
                             d->format->start_time,ms,d->source.count,proposed,5)) return -1;
    int64_t state[3]={0}, first=-1;
    for (size_t i=0;i<d->source.count;i++) {
        if (interrupted(d)) return -2;
        const int64_t *row=d->source.rows+i*INDEX_WORDS;
        if (row[0]!=d->stream[1]) continue;
        if (first<0) first=(int64_t)i;
        if (!redux_aac_seek_row(row,INDEX_WORDS,rate,state,3)) return -1;
    }
    if (first>=0) { memcpy(trim,proposed,sizeof(proposed)); *limit=state[1]; }
    return first;
}

extern int32_t redux_compressed_replay_begin(int32_t,int32_t,int64_t,uint64_t,int32_t,int64_t *,size_t);
extern int32_t redux_compressed_replay_row(const int64_t *,size_t,int32_t,uint64_t,int64_t *,size_t);

// E-AC3/AC3 dither and MP3 reservoir/decoder state depend on prior packets. Validate
// the selected indexed stream with a cancellation point per row; on success
// replay only the actual indexed packets from a fresh decoder.
static int compressed_replay_prepare(Decode *d, int64_t ms, int64_t *first, int64_t *before) {
    if (!d || !d->format || !d->source.rows || !d->codec[1] || d->stream[1] < 0) return 0;
    int codec = d->codec[1]->codec_id == AV_CODEC_ID_EAC3 ? 1 :
        d->codec[1]->codec_id == AV_CODEC_ID_AC3 ? 2 :
        d->codec[1]->codec_id == AV_CODEC_ID_MP3 && d->format->nb_streams == 1 && d->stream[0] < 0 ? 3 :
        d->codec[1]->codec_id == AV_CODEC_ID_VORBIS && d->format->nb_streams == 1 && d->stream[0] < 0 ? 4 :
        d->codec[1]->codec_id == AV_CODEC_ID_OPUS && d->format->nb_streams == 1 && d->stream[0] < 0 ? 5 : 0;
    int64_t state[4] = {0};
    if (!redux_compressed_replay_begin(1,codec,ms,d->source.count,d->stream[1],state,4)) return 0;
    for (size_t i=0; i<d->source.count; ++i) {
        if (interrupted(d)) return -1;
        if (!redux_compressed_replay_row(d->source.rows+i*INDEX_WORDS,INDEX_WORDS,d->stream[1],i,state,4)) return 0;
    }
    if (state[0] < 0 || state[1] < 1) return 0;
    *first=state[0]; *before=state[3]; return 1;
}

// Read FFmpeg-owned fields only; Blood selects the specialized seek path.
static int unpack_seek_eligible(const Decode *d, int kind, int64_t ms) {
    if (!d->format || d->format->nb_streams < 1 || !d->format->streams ||
        !d->format->streams[0] || !d->format->streams[0]->codecpar) return 0;
    const AVStream *st = d->format->streams[0];
    const AVCodecParameters *p = st->codecpar;
    const int codec = kind == 1 ? p->codec_id == AV_CODEC_ID_WAVPACK :
        kind == 2 ? (p->codec_id == AV_CODEC_ID_ADPCM_IMA_WAV || p->codec_id == AV_CODEC_ID_ADPCM_MS) : 1;
    const int video = kind == 1 ? d->stream[0] >= 0 : d->codec[0] != NULL;
    const int64_t facts[] = {d->source.rows != NULL, d->format->iformat != NULL,
        d->format->nb_streams, d->stream[1], video, d->format->start_time,
        p->sample_rate, st->time_base.num, st->time_base.den, codec, d->unpack,
        p->extradata != NULL && p->extradata_size >= 2, p->block_align, ms};
    return redux_unpack_seek_eligible(kind, facts, sizeof(facts)/sizeof(facts[0]));
}

extern int32_t redux_pcm_seek_eligible(const int64_t *, size_t);
extern int64_t redux_pcm_seek_plan(const int64_t *, size_t, int32_t, int32_t, int64_t, int64_t *, size_t);

// Only the direct, single-stream PCM route has a checked, contiguous source
// grid. Blood chooses the phase-aligned sample and validates each packet.
static int64_t pcm_seek_packet(const Decode *d, int64_t ms, int64_t trim[5], int64_t *skip) {
    if (!d->format || !d->format->nb_streams || !d->format->streams ||
        !d->format->streams[0] || !d->format->streams[0]->codecpar) return -1;
    const AVStream *st = d->format->streams[0];
    const AVCodecParameters *p = st->codecpar;
    const int64_t facts[] = {d->source.rows != NULL, d->format->iformat != NULL,
        d->format->nb_streams, d->stream[1], d->stream[0] >= 0, d->format->start_time,
        d->unpack, p->sample_rate, st->time_base.num, st->time_base.den, p->block_align};
    if (!redux_pcm_seek_eligible(facts, sizeof(facts)/sizeof(facts[0]))) return -1;
    int64_t plan[3] = {0};
    int64_t packet = redux_pcm_seek_plan(d->source.rows, d->source.count * INDEX_WORDS,
                                           p->sample_rate, p->block_align, ms, plan, 3);
    // A valid direct container may have a non-contiguous or differently
    // timestamped grid. Keep its existing indexed seek unless this exact
    // phase-aligned plan can be proven.
    if (packet < 0) return -1;
    if (!redux_sample_trim_plan(trim, 5, TRIM_FLAC, ms, plan[1], plan[2])) return -2;
    *skip = plan[0];
    return packet;
}

extern int64_t redux_tta_resampled_seek_plan(const int64_t *, size_t, int32_t, int64_t, int64_t, int64_t *, size_t);

static int64_t tta_resampled_seek_packet(const Decode *d, int64_t ms, int64_t trim[5], int64_t *skip) {
    if (!d->format || d->format->iformat || !d->source.rows || d->format->nb_streams != 1 ||
        d->stream[1] != 0 || d->stream[0] >= 0 || d->format->start_time != 0 || d->unpack != 4 ||
        !d->format->streams || !d->format->streams[0] || !d->format->streams[0]->codecpar) return -1;
    const AVStream *st = d->format->streams[0];
    const AVCodecParameters *p = st->codecpar;
    if (p->sample_rate == 48000 || st->time_base.num != 1 || st->time_base.den != p->sample_rate ||
        !p->extradata || p->extradata_size != 22) return -1;
    int64_t plan[3] = {0};
    int64_t packet = redux_tta_resampled_seek_plan(d->source.rows, d->source.count * INDEX_WORDS,
        p->sample_rate, AV_RL32(p->extradata + 14), ms, plan, 3);
    // A valid direct container may have a non-contiguous or differently
    // timestamped grid. Keep its existing indexed seek unless this exact
    // phase-aligned plan can be proven.
    if (packet < 0) return -1;
    if (!redux_sample_trim_plan(trim, 5, TRIM_FLAC, ms, plan[1], plan[2])) return -2;
    *skip = plan[0];
    return packet;
}

extern int64_t redux_wavpack_resampled_seek_plan(const int64_t *, size_t, int32_t, int64_t, int64_t *, size_t);
static int64_t wavpack_resampled_seek_packet(const Decode *d, int64_t ms, int64_t trim[5], int64_t *skip) {
    if (!d->format || d->format->iformat || !d->source.rows || d->format->nb_streams != 1 ||
        d->stream[1] != 0 || d->stream[0] >= 0 || d->format->start_time != 0 || d->unpack ||
        !d->codec[1] || d->codec[1]->codec_id != AV_CODEC_ID_WAVPACK || !d->format->streams ||
        !d->format->streams[0] || !d->format->streams[0]->codecpar) return -1;
    const AVStream *st=d->format->streams[0]; const AVCodecParameters *p=st->codecpar;
    if (p->sample_rate == 48000 || st->time_base.num != 1 || st->time_base.den != p->sample_rate) return -1;
    int64_t plan[3] = {0};
    int64_t packet = redux_wavpack_resampled_seek_plan(d->source.rows, d->source.count * INDEX_WORDS,
                                                        p->sample_rate, ms, plan, 3);
    if (packet < 0) return -1;
    // Mode 7 supplies the source-layout and source-rate guards also needed
    // by the WavPack resampler. AAC replay remains restricted to MP4 AAC.
    if (!redux_sample_trim_plan(trim, 5, TRIM_AAC, ms, plan[1], plan[2])) return -2;
    *skip=plan[0]; return packet;
}

extern int64_t redux_alac_seek_plan(const int64_t *, size_t, int32_t, int32_t, int64_t, int64_t *, size_t);

// Only validated zero-origin, audio-only ALAC is eligible for exact bounded
// packet restart. Leave other layouts on their existing indexed route.
static int64_t mp4_alac_seek_packet(const Decode *d, int64_t ms, int64_t trim[5], int64_t *skip) {
    if (!d->format || !d->direct_mp4 || d->format->iformat || !d->source.rows ||
        d->format->nb_streams != 1 || d->stream[1] != 0 || d->stream[0] >= 0 ||
        d->format->start_time != 0 || d->unpack || !d->codec[1] ||
        d->codec[1]->codec_id != AV_CODEC_ID_ALAC || !d->format->streams ||
        !d->format->streams[0] || !d->format->streams[0]->codecpar) return -1;
    const AVStream *st=d->format->streams[0]; const AVCodecParameters *p=st->codecpar;
    if (st->time_base.num != 1 || st->time_base.den != p->sample_rate ||
        !p->extradata || p->extradata_size != 36 || AV_RB32(p->extradata) != 36 ||
        AV_RB32(p->extradata+4) != MKBETAG('a','l','a','c')) return -1;
    uint32_t frame=AV_RB32(p->extradata+12);
    if (!frame || frame > 1048576) return -1;
    int64_t plan[3] = {0};
    int64_t packet=redux_alac_seek_plan(d->source.rows,d->source.count*INDEX_WORDS,
                                        p->sample_rate,(int32_t)frame,ms,plan,3);
    if (packet < 0) return -1;
    if (!redux_sample_trim_plan(trim,5,TRIM_AAC,ms,plan[1],plan[2])) return -2;
    *skip=plan[0]; return packet;
}

static int64_t wavpack_seek_packet(const Decode *d, int64_t ms, int64_t trim[5]) {
    if (!unpack_seek_eligible(d, 1, ms)) return -1;
    return redux_wavpack_seek_index(d->source.rows,d->source.count*INDEX_WORDS,ms,trim,5);
}

/* Return -1 when ineligible, -2 for a malformed eligible index, otherwise
 * the selected packet or count at EOF; bounds = [first, total] 48k frames. */
static int64_t adpcm_wav_seek_packet(const Decode *d, int64_t ms, int64_t bounds[2]) {
    if (!unpack_seek_eligible(d, 2, ms)) return -1;
    const AVCodecParameters *p = d->format->streams[0]->codecpar;
    int spb = AV_RL16(p->extradata);
    const char *name = avcodec_get_name(p->codec_id);
    if (!name || !spb || !d->source.count || d->source.count > 524288) return -2;
    for (size_t i = 0; i < d->source.count; ++i) {
        const int64_t *row = d->source.rows + i*INDEX_WORDS;
        if (!row[1] || row[2] != p->block_align ||
            redux_adpcm_sample_count((const uint8_t *)name, strlen(name), p->ch_layout.nb_channels,
                p->block_align, p->extradata, p->extradata_size,
                (const uint8_t *)(uintptr_t)row[1], (size_t)row[2]) != spb) return -2;
    }
    int64_t n = redux_adpcm_wav_seek_index(d->source.rows, d->source.count*INDEX_WORDS,
                                            spb, p->block_align, ms, bounds, 2);
    return n < 0 ? -2 : n;
}

/* Keep container preroll for multiplexed, shifted or non-sample time bases. */
static int64_t flac_seek_packet(const Decode *d, int64_t ms, int64_t *sample) {
    if (!unpack_seek_eligible(d, 3, ms)) return -1;
    const int rate = d->format->streams[0]->codecpar->sample_rate;
    return redux_flac_seek_index(d->source.rows, d->source.count * INDEX_WORDS, rate, ms, sample, 1);
}

/* Only a contiguous, zero-origin single native FLAC stream can use the
 * bounded SWR warmup. The 48 kHz path is unchanged. */
static int64_t flac_resampled_seek_packet(const Decode *d, int64_t ms, int64_t plan[3]) {
    if (!unpack_seek_eligible(d, 4, ms)) return -1;
    const int rate = d->format->streams[0]->codecpar->sample_rate;
    int64_t packet = redux_flac_resampled_seek_index(d->source.rows, d->source.count * INDEX_WORDS, rate, ms, plan, 3);
    return packet < 0 ? -2 : packet;
}

static int audio_route(Decode *d, int index) {
    if (!d->format || index < 0 || (unsigned)index >= d->format->nb_streams ||
        !d->format->streams[index] || !d->format->streams[index]->codecpar) return 0;
    if (!redux_unpack_source_allowed(d->source.rows != NULL, d->format->iformat != NULL)) return 0;
    const AVCodecParameters *p = d->format->streams[index]->codecpar;
    const char *name = avcodec_get_name(p->codec_id);
    if (!name || p->extradata_size < 0) return 0;
    int route = redux_unpack_route((const uint8_t *)name, strlen(name), p->bits_per_coded_sample,
        p->ch_layout.nb_channels, p->sample_rate, p->block_align, p->extradata, p->extradata_size);
    if (!route) return 0;
    int signature = 0;
    const uint8_t empty = 0;
    const int native_layout = p->ch_layout.order == AV_CHANNEL_ORDER_NATIVE;
    const uint64_t mask = native_layout ? p->ch_layout.u.mask : 0;
    for (size_t i = 0; i < d->source.count; ++i) {
        const int64_t *row = d->source.rows + INDEX_WORDS*i;
        if (row[0] != index) continue;
        const uint8_t *data = &empty;
        size_t len = 0;
        if (route == 5 || route == 6 || route == 7) {
            // This guard makes the pointer/slice safe before Blood reads it.
            if (!row[1] || row[2] <= 0 || row[2] > 16 * 1024 * 1024) return 0;
            data = (const uint8_t *)(uintptr_t)row[1];
            len = (size_t)row[2];
        }
        if (!redux_unpack_probe_row(route, p->bits_per_coded_sample, p->ch_layout.nb_channels,
                p->sample_rate, p->block_align, row, INDEX_WORDS, data, len,
                native_layout, mask, &signature, 1)) return 0;
    }
    return redux_unpack_probe_finish(route, signature);
}

static int audio_receive(Decode *d) {
    if (!d->unpack_pending) return d->unpack_end ? AVERROR_EOF : AVERROR(EAGAIN);
    d->unpack_pending = 0;
    AVFrame *f = d->frame;
    const AVPacket *packet = d->packet;
    const AVStream *stream = d->format->streams[d->stream[1]];
    const AVCodecParameters *p = stream->codecpar;
    const char *name = avcodec_get_name(p->codec_id);
    int channels = p->ch_layout.nb_channels;
    int64_t expected = av_rescale_q(packet->duration, stream->time_base, (AVRational){1, p->sample_rate});
    int capacity = redux_unpack_count((const uint8_t *)name, strlen(name), p->bits_per_coded_sample,
        channels, p->sample_rate, p->block_align, p->extradata, p->extradata_size,
        packet->data, packet->size, expected);
    if (d->unpack == 5) capacity = redux_pcm_dvd_stream_count(p->bits_per_coded_sample,
        channels, p->sample_rate, packet->data, packet->size, d->ima4_state, 4);
    if (!redux_unpack_capacity_ok(channels, capacity)) return AVERROR_INVALIDDATA;
    f->format = AV_SAMPLE_FMT_FLT;
    f->sample_rate = p->sample_rate;
    f->nb_samples = capacity;
    f->best_effort_timestamp = f->pts = packet->pts;
    f->duration = packet->duration;
    int r = av_channel_layout_copy(&f->ch_layout, &p->ch_layout);
    if (r >= 0) r = av_frame_get_buffer(f, 0);
    if (r < 0) return r;
    const int64_t flac_sample = d->flac_sample;
    const int flac_tail = d->unpack != 6 && flac_sample != 0;
    if (flac_tail) d->flac_sample = 0;
    int frames = redux_unpack_block(d->unpack, (const uint8_t *)name, strlen(name),
        p->bits_per_coded_sample, channels, p->sample_rate, p->block_align,
        p->extradata, p->extradata_size, packet->data, packet->size, expected,
        flac_sample, d->ima4_state, 4, (float *)f->data[0], (size_t)capacity * channels);
    if (flac_tail) {
        if (flac_sample < 1) return AVERROR_INVALIDDATA;
        f->best_effort_timestamp = f->pts = flac_sample - 1;
        f->duration = frames;
    }
    size_t size = 0;
    const uint8_t *trim = av_packet_get_side_data(packet, AV_PKT_DATA_SKIP_SAMPLES, &size);
    const uint8_t empty = 0;
    frames = redux_unpack_trim(frames, capacity, trim != NULL, trim ? trim : &empty, trim ? size : 0);
    if (frames < 0) return AVERROR_INVALIDDATA;
    if (d->seek_skip) {
        if ((d->unpack != 1 && d->unpack != 4) || d->seek_skip < 0 || d->seek_skip >= frames || channels <= 0 || !f->data[0]) return AVERROR_INVALIDDATA;
        size_t skip = (size_t)d->seek_skip * (size_t)channels;
        size_t keep = (size_t)(frames - d->seek_skip) * (size_t)channels;
        memmove((float *)f->data[0], (float *)f->data[0] + skip, keep * sizeof(float));
        frames -= (int)d->seek_skip;
        d->seek_skip = 0;
    }
    f->nb_samples = frames;
    return 0;
}

