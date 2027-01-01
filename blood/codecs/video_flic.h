/* Indexed 8-bit and RGB555 FLI/FLC: Blood owns pixel/palette decoding. Packet bytes
 * remain borrowed from PacketSource; preflight never retains or copies them. */
extern uint32_t redux_flic_decode_frame(const uint8_t *, size_t, uint32_t, uint32_t, uint32_t,
                                       uint8_t *, size_t, uint8_t *, size_t, uint8_t *, size_t);
extern uint32_t redux_flic_seek_validate(const int64_t *, size_t, int32_t);
extern int64_t redux_flic_seek_index(const int64_t *, size_t, int32_t, int64_t);
struct FlicVideo { uint8_t palette[768]; uint8_t *raster, *bgra; size_t pixels, raster_size; int width, height, depth, pending, end; };
static void flic_free(struct FlicVideo **slot) {
    if (!slot || !*slot) return;
    struct FlicVideo *s=*slot; av_free(s->raster); av_free(s->bgra); av_free(s); *slot=NULL;
}
static void flic_reset(struct FlicVideo *s) {
    if (!s) return;
    memset(s->palette,0,sizeof(s->palette)); memset(s->raster,0,s->raster_size);
    s->pending=s->end=0;
}
static void flic_abort_seek(Decode *d) {
    if (!d->flic) return;
    flic_reset(d->flic);
    d->source.video=d->stream[0];
    d->source.video_start=d->source.cursor=0;
    d->held_frame=0;
    av_packet_unref(d->packet);
    memset(d->state,0,sizeof(d->state));
}
/* NULL means use the ordinary codec. Check interrupted(d) separately: a
 * cancelled preflight must fail open, never silently select a fallback. */
static struct FlicVideo *flic_prepare(Decode *d, int index) {
    if (!d->source.rows || d->format->iformat || d->format->nb_streams!=1 || index!=0) return NULL;
    const AVCodecParameters *p=d->format->streams[index]->codecpar;
    if (p->codec_id!=AV_CODEC_ID_FLIC || p->extradata_size!=128 || !p->extradata ||
        (AV_RL16(p->extradata+4)!=0xaf11 && AV_RL16(p->extradata+4)!=0xaf12) ||
        (AV_RL16(p->extradata+12)!=8 && AV_RL16(p->extradata+12)!=15 && AV_RL16(p->extradata+12)!=16) || p->width<1 || p->height<1 || p->width>8192 || p->height>8192) return NULL;
    size_t pixels=(size_t)p->width*(size_t)p->height;
    if (pixels>4*1024*1024 || d->source.count==0 || d->source.count>500000 ||
        (d->format->start_time != 0 && d->format->start_time != AV_NOPTS_VALUE) ||
        d->format->streams[index]->time_base.num != 1 || d->format->streams[index]->time_base.den != 1000000 ||
        !redux_flic_seek_validate(d->source.rows,d->source.count*INDEX_WORDS,index)) return NULL;
    struct FlicVideo *s=av_mallocz(sizeof(*s)); if(!s) return NULL;
    s->pixels=pixels; s->width=p->width; s->height=p->height; s->depth=AV_RL16(p->extradata+12);
    s->raster_size=pixels*(s->depth==8 ? 1 : 2);
    s->raster=av_mallocz(s->raster_size); s->bgra=av_malloc(pixels*4);
    if(!s->raster || !s->bgra) {flic_free(&s);return NULL;}
    size_t frames=0, bytes=0;
    for(size_t i=0;i<d->source.count;i++) {
        if(interrupted(d)){flic_free(&s);return NULL;}
        const int64_t *row=d->source.rows+i*INDEX_WORDS;
        if(row[0]!=index || row[1]==0 || row[2]<16 || row[2]>16*1024*1024 ||
           row[7] || row[8] || (!!(row[6]&1) != (frames==0)) ||
           (size_t)row[2]>256*1024*1024-bytes) {flic_free(&s);return NULL;}
        bytes+=(size_t)row[2]; frames++;
        if(!redux_flic_decode_frame((const uint8_t *)(uintptr_t)row[1],(size_t)row[2],
             (uint32_t)s->width,(uint32_t)s->height,(uint32_t)s->depth,s->palette,sizeof(s->palette),
             s->raster,s->raster_size,s->bgra,s->pixels*4)) {flic_free(&s);return NULL;}
    }
    if(!frames || interrupted(d)){flic_free(&s);return NULL;}
    flic_reset(s); return s;
}
/* Reconstruct all delta state before the requested displayed frame. No packet
 * ownership changes; a failed/cancelled seek is reported to the caller. */
static int flic_prime_seek(Decode *d, int64_t target_ms) {
    struct FlicVideo *s=d->flic;
    if (!s) return 0;
    int64_t at=redux_flic_seek_index(d->source.rows,d->source.count*INDEX_WORDS,d->stream[0],target_ms);
    if (at<0 || (size_t)at>=d->source.count) return AVERROR_INVALIDDATA;
    for (size_t i=0;i<(size_t)at;i++) {
        if (interrupted(d)) return AVERROR_EXIT;
        const int64_t *row=d->source.rows+i*INDEX_WORDS;
        if (!redux_flic_decode_frame((const uint8_t *)(uintptr_t)row[1],(size_t)row[2],
            (uint32_t)s->width,(uint32_t)s->height,(uint32_t)s->depth,
            s->palette,sizeof(s->palette),s->raster,s->raster_size,s->bgra,s->pixels*4)) return AVERROR_INVALIDDATA;
    }
    if (interrupted(d)) return AVERROR_EXIT;
    d->source.video=d->stream[0];
    d->source.video_start=d->source.cursor=(size_t)at;
    return 0;
}
static int flic_send(Decode *d, int drain) {
    struct FlicVideo *s=d->flic;
    if(s->pending) return 1;
    s->pending=!drain; s->end=!!drain; return 0;
}
static int flic_receive(Decode *d) {
    struct FlicVideo *s=d->flic;
    if(!s->pending) return s->end ? AVERROR_EOF : AVERROR(EAGAIN);
    if(interrupted(d)) return AVERROR_EXIT;
    AVFrame *f=d->frame; AVPacket *p=d->packet;
    f->format=AV_PIX_FMT_BGRA; f->width=s->width; f->height=s->height;
    f->best_effort_timestamp=f->pts=p->pts; f->duration=p->duration;
    if(p->flags & AV_PKT_FLAG_KEY) f->flags |= AV_FRAME_FLAG_KEY;
    int r=av_frame_get_buffer(f,0); if(r<0) return r;
    if(!redux_flic_decode_frame(p->data,(size_t)p->size,(uint32_t)s->width,(uint32_t)s->height,(uint32_t)s->depth,
       s->palette,sizeof(s->palette),s->raster,s->raster_size,s->bgra,s->pixels*4)) return AVERROR_INVALIDDATA;
    for(int y=0;y<s->height;y++) memcpy(f->data[0]+(size_t)y*f->linesize[0],s->bgra+(size_t)y*s->width*4,(size_t)s->width*4);
    s->pending=0; return 0;
}
