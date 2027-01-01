#include "decode.h"
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/avutil.h>
#include <libavutil/common.h>
#include <libavutil/channel_layout.h>
#include <libavutil/display.h>
#include <libavutil/imgutils.h>
#include <libavutil/hwcontext.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>
#include <libavutil/time.h>
#include <stdatomic.h>
#include <ctype.h>
#include <libswscale/swscale.h>
#include <libswresample/swresample.h>
#include <stdlib.h>
#include <string.h>
#include "packets.h"

/* Blood owns speaker mapping and sample mixing; C supplies FFmpeg buffers. */
extern uint32_t redux_mixer_matrix(const int32_t *, size_t, float *, size_t, float, float, float, uint32_t);
extern int64_t redux_mixer_downmix(const float *, size_t, float *, size_t, const float *, size_t, uint32_t);
extern uint32_t redux_hdr_prepare(double *, size_t, uint32_t);
extern uint32_t redux_hdr_bgra64_lut(const uint8_t *, size_t, uint8_t *, size_t, uint32_t, uint32_t, const double *, size_t);
extern int32_t redux_raw_pixel_convert(const uint8_t *, size_t, uint32_t, uint32_t,
    int64_t, int32_t, int32_t, const uint8_t *, size_t, uint8_t *, size_t);

extern int32_t redux_decoder_audio_format_policy(int32_t, int32_t, int32_t, int32_t, int32_t, int32_t, int32_t);
extern int32_t redux_decoder_audio_trim_valid(int32_t, int32_t, int32_t);
extern int64_t redux_decoder_audio_end(int64_t, int64_t);
extern int64_t redux_decoder_timestamp(int64_t, int64_t, int32_t);
extern int32_t redux_decoder_color_value(int32_t, int32_t, int32_t);
extern int64_t redux_decoder_bgra_size(int32_t, int32_t);
extern int32_t redux_decoder_hdr_policy(int32_t, int32_t, int32_t, int32_t, int32_t);
extern int32_t redux_decoder_audio_size_policy(int32_t, int32_t);

typedef struct DecodeCancel { atomic_int cancelled; } DecodeCancel;
typedef struct DecodeRange { char *path; int64_t offset, length, start; } DecodeRange;
typedef struct DecodeRanges { DecodeRange *items; int count, capacity; int64_t size, position, xa_sectors; AVIOContext *file; int file_index; } DecodeRanges;
extern int32_t redux_decode_xa_read(int64_t, int64_t, int64_t *, size_t);
static _Thread_local char open_error[AV_ERROR_MAX_STRING_SIZE + 96];
uint64_t redux_codec_cancel_new(void) {
    DecodeCancel *c = malloc(sizeof(*c));
    if (c) atomic_init(&c->cancelled, 0);
    return (uint64_t)(uintptr_t)c;
}
void redux_codec_cancel_set(uint64_t h) {
    DecodeCancel *c = (DecodeCancel *)(uintptr_t)h;
    if (c) atomic_store_explicit(&c->cancelled, 1, memory_order_relaxed);
}
void redux_codec_cancel_free(uint64_t h) { free((void *)(uintptr_t)h); }
int32_t redux_codec_cancelled(uint64_t h) {
    DecodeCancel *cancel = (DecodeCancel *)(uintptr_t)h;
    return cancel && atomic_load_explicit(&cancel->cancelled, memory_order_relaxed);
}
uint64_t redux_codec_open_error(void) { return (uint64_t)(uintptr_t)open_error; }

typedef struct Reader {
    void *source;
    int32_t (*read)(void *, uint8_t *, int32_t);
    int64_t (*seek)(void *, int64_t, int32_t);
} Reader;

struct FlicVideo;
static void flic_free(struct FlicVideo **slot);
typedef struct EncodedLease {
    atomic_uint references;
    atomic_int active;
    int32_t stream;
    uint32_t codec;
    const int64_t *rows;
    uint64_t count;
} EncodedLease;
static void encoded_lease_put(EncodedLease *lease) {
    if (lease && atomic_fetch_sub_explicit(&lease->references,1,memory_order_acq_rel)==1) free(lease);
}
extern int32_t redux_bitstream_seek_whole(int32_t,uint32_t);
extern int32_t redux_bitstream_frame_provenance(const int64_t *,size_t);
typedef struct Decode {
    Reader reader;
    AVFormatContext *format;
    PacketSource source;
    AVIOContext *custom_io;
    AVIOContext *network_io;
    struct RadioInput *radio;
    DecodeRanges *ranges;
    DecodeCancel *cancel;
    atomic_int_fast64_t deadline;
    int held_frame;
    AVCodecContext *codec[2];
    int stream[3];
    AVPacket *packet;
    AVFrame *frame;
    AVFrame *software_frame;
    int hardware_eligible, hardware_allowed, hardware_active;
    struct VideoHistory *history;
    int history_lost;
    int64_t *keyframes;
    int keyframe_count, keyframe_capacity;
    struct SwsContext *sws;
    uint8_t *hdr_pixels;
    unsigned int hdr_pixels_capacity;
    double *hdr_lut;
    int hdr_transfer;
    SwrContext *swr;
    uint8_t *output;
    int output_size;
    int64_t timestamp;
    int64_t packet_duration;
    int width, height, output_kind, packed_pixels, native_hdr;
    int renderer_lazy_video, renderer_raw_only;
    int state[10];
    int video_key, video_pts_known, untimed_video, direct_mp4;
    int mpeg_clock_inferred;
    int64_t mpeg_clock[3];
    int64_t display_ordinal;
    int64_t audio_end;
    AVChannelLayout audio_layout;
    int audio_format, audio_rate;
    struct FlicVideo *flic;
    int unpack, unpack_pending, unpack_end;
    int32_t ima4_state[4];
    int64_t flac_sample; // first requested sample + 1, zero when no trim is due
    EncodedLease *encoded_lease;
    uint64_t encoded_read_row, encoded_sent_row, encoded_output_row; // ordinal + 1
    int64_t encoded_sent_pts;
    int32_t encoded_sent_stream;
    int64_t seek_skip; // first decoded packet frames before phase-aligned audio anchor
    int64_t compressed_replay_before; // discard only completed early preroll blocks
    uint8_t *initial_audio;
    size_t initial_audio_bytes;
    int64_t initial_audio_timestamp;
    int initial_audio_goal;
    int64_t trim[5]; /* Blood sample clock and post-conversion seek discard. */
    atomic_int_fast64_t aac_replay_progress;
    int64_t aac_replay_limit;
    int audio_mix_channels;
    float audio_matrix[18];
    char error[AV_ERROR_MAX_STRING_SIZE + 64];
} Decode;
static Decode *ctx(uint64_t h) { return (Decode *)(uintptr_t)h; }
static int encoded_lease_live(const Decode *d) {
    const EncodedLease *lease=d ? d->encoded_lease : NULL;
    return lease && atomic_load_explicit(&lease->active,memory_order_acquire) &&
        lease->stream == d->stream[1] && lease->rows == d->source.rows && lease->count == d->source.count;
}
uint64_t redux_codec_encoded_acquire(uint64_t h, int32_t stream, uint32_t codec, uint64_t rows, uint64_t count) {
    Decode *d=ctx(h);
    if (!d || !d->format || !d->source.rows || d->source.rows != (const int64_t *)(uintptr_t)rows ||
        d->source.count != count || stream < 0 || stream != d->stream[1] ||
        (unsigned)stream >= d->format->nb_streams || !d->codec[1] ||
        redux_codec_cancelled((uint64_t)(uintptr_t)d->cancel)) return 0;
    enum AVCodecID id=d->codec[1]->codec_id;
    if (!((codec==1 && id==AV_CODEC_ID_AC3) || (codec==2 && id==AV_CODEC_ID_EAC3) || (codec==3 && id==AV_CODEC_ID_DTS))) return 0;
    EncodedLease *lease=calloc(1,sizeof(*lease));
    if (!lease) return 0;
    atomic_init(&lease->references,2); atomic_init(&lease->active,1);
    lease->stream=stream; lease->codec=codec; lease->rows=d->source.rows; lease->count=count;
    if (d->encoded_lease) { atomic_store_explicit(&d->encoded_lease->active,0,memory_order_release); encoded_lease_put(d->encoded_lease); }
    d->encoded_lease=lease;
    d->encoded_read_row=d->encoded_sent_row=d->encoded_output_row=0;
    return (uint64_t)(uintptr_t)lease;
}
void redux_codec_encoded_release(uint64_t h) {
    EncodedLease *lease=(EncodedLease *)(uintptr_t)h;
    if (!lease) return;
    atomic_store_explicit(&lease->active,0,memory_order_release);
    encoded_lease_put(lease);
}
uint64_t redux_codec_encoded_row(uint64_t h,uint64_t token,int64_t time,const float *samples,uint64_t count) {
    Decode *d=ctx(h); EncodedLease *lease=(EncodedLease *)(uintptr_t)token;
    if (!d || !lease || d->encoded_lease!=lease || !encoded_lease_live(d) ||
        d->output_kind!=2 || d->timestamp!=time || !samples || !d->output || !count || (count&1) || count>(uint64_t)INT_MAX/4 ||
        d->output_size!=(int)(count*4) || !d->encoded_output_row || d->encoded_output_row>lease->count ||
        memcmp(d->output,samples,(size_t)count*4)!=0) return 0;
    uint64_t row=d->encoded_output_row;
    d->encoded_output_row=0;
    return row;
}
int64_t redux_codec_monotonic_ms(void) { return av_gettime_relative() / 1000; }
int32_t redux_codec_hardware_preference(void) {
    char *value = NULL;
    size_t size = 0;
    if (_dupenv_s(&value, &size, "REDUX_D3D11VA") != 0) return 0;
    int enabled = !value || (strcmp(value, "0") != 0 && _stricmp(value, "false") != 0 && _stricmp(value, "off") != 0);
    free(value);
    return enabled;
}
static enum AVPixelFormat choose_format(AVCodecContext *codec, const enum AVPixelFormat *formats) {
    (void)codec;
    for (const enum AVPixelFormat *p = formats; *p != AV_PIX_FMT_NONE; ++p)
        if (*p == AV_PIX_FMT_D3D11) return *p;
    for (const enum AVPixelFormat *p = formats; *p != AV_PIX_FMT_NONE; ++p) {
        const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(*p);
        if (desc && !(desc->flags & AV_PIX_FMT_FLAG_HWACCEL)) return *p;
    }
    return AV_PIX_FMT_NONE;
}
static int open_decoder(Decode *d, int index, int video, AVCodecContext **out) {
    AVCodecParameters *p = d->format->streams[index]->codecpar;
    const AVCodec *codec = avcodec_find_decoder(p->codec_id);
    if (!codec) return AVERROR_DECODER_NOT_FOUND;
    AVCodecContext *c = avcodec_alloc_context3(codec);
    if (!c) return AVERROR(ENOMEM);
    int r = avcodec_parameters_to_context(c, p);
    c->pkt_timebase = d->format->streams[index]->time_base;
    if (r < 0) { avcodec_free_context(&c); return r; }
    if (!video && d->radio) c->flags |= AV_CODEC_FLAG_COPY_OPAQUE;
    if (!video && p->codec_id == AV_CODEC_ID_APE)
        c->err_recognition |= AV_EF_CRCCHECK | AV_EF_EXPLODE;
    if (video && d->hardware_allowed) {
        for (int i = 0;; ++i) {
            const AVCodecHWConfig *cfg = avcodec_get_hw_config(codec, i);
            if (!cfg) break;
            if (cfg->device_type == AV_HWDEVICE_TYPE_D3D11VA && cfg->pix_fmt == AV_PIX_FMT_D3D11 &&
                (cfg->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX)) {
                AVBufferRef *device = NULL;
                if (av_hwdevice_ctx_create(&device, AV_HWDEVICE_TYPE_D3D11VA, NULL, NULL, 0) >= 0) {
                    c->hw_device_ctx = device;
                    c->get_format = choose_format;
                }
                break;
            }
        }
    }
    r = avcodec_open2(c, codec, NULL);
    if (r < 0 && c->hw_device_ctx) {
        avcodec_free_context(&c);
        c = avcodec_alloc_context3(codec);
        if (!c) return AVERROR(ENOMEM);
        r = avcodec_parameters_to_context(c, p);
        c->pkt_timebase = d->format->streams[index]->time_base;
        if (r >= 0) r = avcodec_open2(c, codec, NULL);
    }
    if (r < 0) { avcodec_free_context(&c); return r; }
    *out = c;
    return 0;
}
static int interrupted(void *opaque) {
    Decode *d = opaque;
    int64_t deadline = atomic_load_explicit(&d->deadline, memory_order_relaxed);
    return (d->cancel && atomic_load_explicit(&d->cancel->cancelled, memory_order_relaxed)) ||
           (deadline && av_gettime_relative() >= deadline);
}
static void arm_io(Decode *d) {
    atomic_store_explicit(&d->deadline, av_gettime_relative() + 15000000, memory_order_relaxed);
}
static int64_t origin_ms(Decode *d) {
    return d->format->start_time == AV_NOPTS_VALUE ? 0 : d->format->start_time / 1000;
}
static int fail(Decode *d, const char *what, int err) {
    char detail[AV_ERROR_MAX_STRING_SIZE];
    if (err == AVERROR_EXIT && d->cancel && atomic_load_explicit(&d->cancel->cancelled, memory_order_relaxed))
        snprintf(detail, sizeof(detail), "cancelled");
    else if (err == AVERROR_EXIT && interrupted(d))
        snprintf(detail, sizeof(detail), "I/O deadline exceeded");
    else av_strerror(err, detail, sizeof(detail));
    snprintf(d->error, sizeof(d->error), "%s: %s", what, detail);
    return -1;
}
#include "recovery.h"
uint64_t redux_codec_ranges_new(void) {
    open_error[0] = 0;
    DecodeRanges *ranges = av_mallocz(sizeof(*ranges));
    if (!ranges) snprintf(open_error, sizeof(open_error), "allocate ranges: out of memory");
    if (ranges) ranges->file_index = -1;
    return (uint64_t)(uintptr_t)ranges;
}
void redux_codec_ranges_free(uint64_t h) {
    DecodeRanges *ranges = (DecodeRanges *)(uintptr_t)h;
    if (!ranges) return;
    avio_closep(&ranges->file);
    for (int i = 0; i < ranges->count; ++i) av_free(ranges->items[i].path);
    av_free(ranges->items);
    av_free(ranges);
}
int32_t redux_codec_ranges_add(uint64_t h, uint64_t p, uint64_t offset, uint64_t length) {
    DecodeRanges *ranges = (DecodeRanges *)(uintptr_t)h;
    const char *path = (const char *)(uintptr_t)p;
    if (!ranges || !path || !*path || !length || offset > INT64_MAX || length > INT64_MAX ||
        offset > (uint64_t)INT64_MAX - length || length > (uint64_t)(INT64_MAX - ranges->size) || ranges->count >= 4096) {
        snprintf(open_error, sizeof(open_error), "invalid media range or too many ranges");
        return -1;
    }
    const char *colon = strchr(path, ':');
    int drive = colon == path + 1 && isalpha((unsigned char)path[0]);
    int extended_drive = strlen(path) >= 6 && strncmp(path, "\\\\?\\", 4) == 0 && isalpha((unsigned char)path[4]) && colon == path + 5;
    if (colon && ((!drive && !extended_drive) || strchr(colon + 1, ':'))) {
        snprintf(open_error, sizeof(open_error), "range source must be a local file path");
        return -1;
    }
    if (ranges->count == ranges->capacity) {
        int capacity = ranges->capacity ? ranges->capacity * 2 : 8;
        DecodeRange *items = av_realloc_array(ranges->items, capacity, sizeof(*items));
        if (!items) { snprintf(open_error, sizeof(open_error), "allocate ranges: out of memory"); return -1; }
        ranges->items = items; ranges->capacity = capacity;
    }
    char *copy = av_strdup(path);
    if (!copy) { snprintf(open_error, sizeof(open_error), "allocate path: out of memory"); return -1; }
    ranges->items[ranges->count++] = (DecodeRange){ copy, (int64_t)offset, (int64_t)length, ranges->size };
    ranges->size += (int64_t)length;
    return 0;
}
int32_t redux_codec_xa_layout(uint64_t handle, uint64_t bytes) {
    DecodeRanges *r = (DecodeRanges *)(uintptr_t)handle;
    if (!r || r->count != 1 || bytes < 2324 || bytes > INT64_MAX || bytes % 2324 ||
        r->size % 2352 || (uint64_t)(r->size / 2352) != bytes / 2324) return -1;
    r->xa_sectors = r->size / 2352;
    r->size = (int64_t)bytes;
    return 0;
}
static int open_range_file(Decode *d, int index) {
    DecodeRanges *ranges = d->ranges;
    if (ranges->file && ranges->file_index == index) return 0;
    avio_closep(&ranges->file);
    ranges->file_index = -1;
    AVDictionary *options = NULL;
    av_dict_set(&options, "protocol_whitelist", "file", 0);
    AVIOInterruptCB callback = { interrupted, d };
    int r = avio_open2(&ranges->file, ranges->items[index].path, AVIO_FLAG_READ, &callback, &options);
    av_dict_free(&options);
    if (r < 0) return r;
    ranges->file_index = index;
    return 0;
}
static int range_read(void *opaque, uint8_t *buffer, int size) {
    Decode *d = opaque;
    DecodeRanges *ranges = d->ranges;
    if (interrupted(d)) return AVERROR_EXIT;
    if (ranges->position >= ranges->size) return AVERROR_EOF;
    int lo = 0, hi = ranges->count;
    while (lo + 1 < hi) {
        int mid = lo + (hi - lo) / 2;
        if (ranges->items[mid].start <= ranges->position) lo = mid; else hi = mid;
    }
    DecodeRange *range = &ranges->items[lo];
    int64_t within = ranges->position - range->start;
    if (ranges->xa_sectors) {
        int64_t span[2];
        if (!redux_decode_xa_read(within, ranges->xa_sectors, span, 2)) return AVERROR_INVALIDDATA;
        within = span[0];
        if (size > span[1]) size = (int)span[1];
    }
    int r = open_range_file(d, lo);
    if (r < 0) return r;
    int64_t target = range->offset + within;
    if (avio_tell(ranges->file) != target) {
        int64_t pos = avio_seek(ranges->file, target, SEEK_SET);
        if (pos < 0) return (int)pos;
        if (pos != target) return AVERROR(EIO);
    }
    int64_t available = range->length - within;
    if (size > available) size = (int)available;
    r = avio_read(ranges->file, buffer, size);
    if (r == AVERROR_EOF || r == 0) return AVERROR_INVALIDDATA;
    if (r < 0) return r;
    ranges->position += r;
    return r;
}
static int64_t range_seek(void *opaque, int64_t offset, int whence) {
    Decode *d = opaque;
    DecodeRanges *ranges = d->ranges;
    if (interrupted(d)) return AVERROR_EXIT;
    whence &= ~AVSEEK_FORCE;
    if (whence == AVSEEK_SIZE) return ranges->size;
    int64_t base = whence == SEEK_SET ? 0 : whence == SEEK_CUR ? ranges->position : whence == SEEK_END ? ranges->size : -1;
    if (base < 0 || (offset > 0 && base > INT64_MAX - offset) || (offset < 0 && offset < -base)) return AVERROR(EINVAL);
    int64_t position = base + offset;
    if (position < 0 || position > ranges->size) return AVERROR(EINVAL);
    ranges->position = position;
    return position;
}
int32_t redux_codec_check_cancel(uint64_t h) {
    Decode *d = ctx(h);
    if (d->cancel && atomic_load_explicit(&d->cancel->cancelled, memory_order_relaxed))
        return fail(d, "decode", AVERROR_EXIT);
    return 0;
}
/* The same conversion handles regular frames and the resampler's drain. */
static int convert_audio(Decode *d, const uint8_t **input, int input_samples, int samples) {
    int channels = d->audio_mix_channels;
    int size_policy = redux_decoder_audio_size_policy(samples, channels);
    if (size_policy == -1) return fail(d, "audio buffer size", AVERROR(EINVAL));
    if (size_policy != 1) return fail(d, "multichannel buffer size", AVERROR(EINVAL));
    av_freep(&d->output);
    d->output = av_malloc((size_t)samples * 8);
    if (!d->output) return fail(d, "allocate audio", AVERROR(ENOMEM));
    uint8_t *mixed = NULL;
    if (channels) {
        mixed = av_malloc((size_t)samples * channels * sizeof(float));
        if (!mixed) return fail(d, "allocate multichannel audio", AVERROR(ENOMEM));
    }
    uint8_t *planes[] = {channels ? mixed : d->output};
    int r = swr_convert(d->swr, planes, samples, input, input_samples);
    if (r >= 0 && channels) {
        int64_t produced = redux_mixer_downmix((const float *)mixed, (size_t)r * channels,
            (float *)d->output, (size_t)samples * 2, d->audio_matrix, (size_t)channels * 2, (uint32_t)channels);
        if (produced != r) r = AVERROR(EINVAL);
    }
    av_free(mixed);
    if (r < 0) return fail(d, "convert audio", r);
    d->output_size = r * 8;
    return r;
}
enum { TRIM_FLAC = 1, TRIM_APE, TRIM_TTA, TRIM_IMA4, TRIM_ADPCM, TRIM_WAVPACK, TRIM_AAC };
extern int32_t redux_sample_trim_plan(int64_t *, size_t, int32_t, int64_t, int64_t, int64_t);
extern int32_t redux_sample_trim_pcm(int64_t *, size_t, uint8_t *, size_t, int32_t);
extern int64_t redux_ima4_seek_index(const int64_t *, size_t, int64_t, int64_t *, size_t);
static int trim_converted(Decode *d, int frames) {
    frames = redux_sample_trim_pcm(d->trim, 5, d->output, (size_t)frames * 8, frames);
    if (frames < 0) return fail(d, "audio seek clock", AVERROR_INVALIDDATA);
    d->output_size = frames * 8;
    if (frames) {
        d->timestamp = d->trim[3];
        d->audio_end = d->trim[4];
    }
    return frames;
}
// Collect a bounded initial MP3 preroll block without losing samples. This
// avoids splitting an integral-millisecond target over rounded timestamps.
static int initial_audio_append(Decode *d, int finish) {
    if (!d->initial_audio_goal) return 0;
    if (d->output_size < 0 || (d->output_size & 7) ||
        (size_t)d->output_size > 524288 - d->initial_audio_bytes)
        return fail(d, "initial audio buffer", AVERROR_INVALIDDATA);
    if (d->output_size) {
        if (!d->initial_audio_bytes) d->initial_audio_timestamp=d->timestamp;
        uint8_t *next=av_realloc(d->initial_audio,d->initial_audio_bytes+(size_t)d->output_size);
        if (!next) return fail(d,"allocate initial audio",AVERROR(ENOMEM));
        d->initial_audio=next;
        memcpy(next+d->initial_audio_bytes,d->output,(size_t)d->output_size);
        d->initial_audio_bytes+=(size_t)d->output_size;
    }
    if (!finish && d->initial_audio_bytes < (size_t)d->initial_audio_goal*8) {
        av_freep(&d->output); d->output_size=0; return 0;
    }
    d->initial_audio_goal=0;
    if (!d->initial_audio_bytes) {av_freep(&d->initial_audio);return 0;}
    av_freep(&d->output);d->output=d->initial_audio;d->initial_audio=NULL;
    d->output_size=(int)d->initial_audio_bytes;d->initial_audio_bytes=0;
    d->timestamp=d->initial_audio_timestamp;d->output_kind=2;return 1;
}
extern int32_t redux_compressed_preroll_frames(int32_t,int32_t,int32_t,int32_t,int64_t);
#include "radio.h"
void redux_codec_close(uint64_t handle) {
    Decode *d = ctx(handle);
    if (!d) return;
    if (d->encoded_lease) { atomic_store_explicit(&d->encoded_lease->active,0,memory_order_release); encoded_lease_put(d->encoded_lease); d->encoded_lease=NULL; }
    clear_history(d);
    flic_free(&d->flic);
    av_freep(&d->output);
    av_freep(&d->initial_audio);
    swr_free(&d->swr);
    av_channel_layout_uninit(&d->audio_layout);
    sws_freeContext(d->sws);
    av_freep(&d->hdr_pixels);
    av_freep(&d->hdr_lut);
    av_frame_free(&d->frame);
    av_frame_free(&d->software_frame);
    av_freep(&d->keyframes);
    av_packet_free(&d->packet);
    release_prefix(&d->source);
    avcodec_free_context(&d->codec[0]);
    avcodec_free_context(&d->codec[1]);
    if (d->format && !d->format->iformat) avformat_free_context(d->format);
    else avformat_close_input(&d->format);
    if (d->custom_io) { av_freep(&d->custom_io->buffer); avio_context_free(&d->custom_io); }
    avio_closep(&d->network_io);
    free_radio(d->radio);
    redux_codec_ranges_free((uint64_t)(uintptr_t)d->ranges);
    free(d);
}
#include "audio_unpack.h"
#include "video_flic.h"
#include "color_planes.h"
static int open_streams(Decode *d, int hardware, int local, const int64_t *selection) {
    d->hardware_eligible = local && (selection || (d->format->pb && (d->format->pb->seekable & AVIO_SEEKABLE_NORMAL)));
    d->hardware_allowed = hardware && d->hardware_eligible;
    enum AVMediaType types[] = {AVMEDIA_TYPE_VIDEO, AVMEDIA_TYPE_AUDIO, AVMEDIA_TYPE_SUBTITLE};
    for (int i = 0; i < 3; i++) {
        int n = selection ? (int)selection[i] : av_find_best_stream(d->format, types[i], -1, -1, NULL, 0);
        d->stream[i] = -1;
        if (n < 0) continue;
        if ((unsigned)n >= d->format->nb_streams || d->format->streams[n]->codecpar->codec_type != types[i])
            return fail(d, "invalid stream selection", AVERROR_INVALIDDATA);
        d->stream[i] = n;
        if (i == 2) continue;
        if (i == 1 && (d->unpack = audio_route(d, n))) {
            reset_audio_unpack(d);
            continue;
        }
        int r = open_decoder(d, n, i == 0, &d->codec[i]);
        if (r < 0) return fail(d, "open decoder", r);
        if (i == 0 && d->source.rows && !d->format->iformat &&
            d->format->streams[n]->codecpar->codec_id == AV_CODEC_ID_FLIC) {
            d->flic = flic_prepare(d, n);
            if (interrupted(d)) return fail(d, "preflight FLIC", AVERROR_EXIT);
        }
    }
    if (!d->codec[0] && !d->codec[1] && !d->unpack && d->stream[2] < 0) return fail(d, "find playable stream", AVERROR_STREAM_NOT_FOUND);
    d->packet = av_packet_alloc();
    d->frame = av_frame_alloc();
    d->software_frame = av_frame_alloc();
    if (!d->packet || !d->frame || !d->software_frame) return fail(d, "allocate packet/frame", AVERROR(ENOMEM));
    return 0;
}
static int finish_open(Decode *d, int hardware, int local) {
    arm_io(d);
    int r = avformat_find_stream_info(d->format, NULL);
    if (r < 0) return fail(d, "probe streams", r);
    return open_streams(d, hardware, local, NULL);
}
#include "direct.h"
static uint64_t codec_open_mode(uint64_t path, uint64_t cancel, int32_t hardware, int station) {
    Decode *d = calloc(1, sizeof(*d));
    open_error[0] = 0;
    if (!d || !path) { free(d); snprintf(open_error, sizeof(open_error), "invalid path or out of memory"); return 0; }
    d->cancel = (DecodeCancel *)(uintptr_t)cancel;
    atomic_init(&d->deadline, 0);
    atomic_init(&d->aac_replay_progress, 0);
    const char *url = (const char *)(uintptr_t)path;
    const char *colon = strchr(url, ':');
    int remote = _strnicmp(url, "http://", 7) == 0 || _strnicmp(url, "https://", 8) == 0;
    if (station && !remote) { snprintf(open_error, sizeof(open_error), "station requires HTTP(S)"); goto bad; }
    int drive = colon == url + 1 && isalpha((unsigned char)url[0]);
    int extended_drive = strlen(url) >= 6 && strncmp(url, "\\\\?\\", 4) == 0 &&
                         isalpha((unsigned char)url[4]) && colon == url + 5;
    int extended_unc = _strnicmp(url, "\\\\?\\UNC\\", 8) == 0;
    if (colon && !remote && !drive && !extended_drive && !extended_unc) {
        snprintf(open_error, sizeof(open_error), "unsupported media protocol");
        goto bad;
    }
    for (int i = 0; i < 3; i++) d->stream[i] = -1;
    d->format = avformat_alloc_context();
    if (!d->format) { fail(d, "allocate format context", AVERROR(ENOMEM)); goto bad; }
    d->format->interrupt_callback = (AVIOInterruptCB){ interrupted, d };
    AVDictionary *options = NULL;
    av_dict_set(&options, "rw_timeout", "15000000", 0);
    if (remote) av_dict_set(&options, "icy", "1", 0);
    av_dict_set(&options, "protocol_whitelist", remote ? "http,https,tcp,tls,crypto" : "file,crypto", 0);
    if (station) {
        av_dict_set(&options, "max_redirects", "0", 0);
        av_dict_set(&options, "tls_verify", "1", 0);
    }
    arm_io(d);
    if (interrupted(d)) { av_dict_free(&options); fail(d, "open media", AVERROR_EXIT); goto bad; }
    int r = remote ? open_network_input(d, url, options, station) : 0;
    const AVInputFormat *station_format = NULL;
    if (r >= 0 && station) {
        r = av_probe_input_buffer2(d->format->pb, &station_format, "", NULL, 0, 65536);
        if (r >= 0 && (!station_format || !station_format->name ||
                       (strcmp(station_format->name, "mp3") && strcmp(station_format->name, "aac")))) {
            r = AVERROR_INVALIDDATA;
        }
        // Network AVIO is already open. The demuxer may not open nested URLs.
        av_dict_set(&options, "protocol_whitelist", "", 0);
    }
    if (r >= 0) r = avformat_open_input(&d->format, url, station_format, &options);
    av_dict_free(&options);
    if (r < 0) { fail(d, "open media", r); goto bad; }
    if (finish_open(d, hardware, !remote) < 0) goto bad;
    return (uint64_t)(uintptr_t)d;
bad:
    if (!open_error[0]) snprintf(open_error, sizeof(open_error), "%s", d->error[0] ? d->error : "media open failed");
    redux_codec_close((uint64_t)(uintptr_t)d);
    return 0;
}
uint64_t redux_codec_open_mode(uint64_t path, uint64_t cancel, int32_t hardware) {
    return codec_open_mode(path, cancel, hardware, 0);
}
uint64_t redux_codec_open_station(uint64_t path, uint64_t cancel) {
    return codec_open_mode(path, cancel, 0, 1);
}
static int reader_read(void *opaque, uint8_t *dst, int size) {
    Decode *d = opaque;
    if (interrupted(d)) return AVERROR_EXIT;
    Reader *reader = &d->reader;
    int n = reader->read(reader->source, dst, size);
    if (interrupted(d)) return AVERROR_EXIT;
    if (n < 0 || n > size) return AVERROR(EIO);
    return n ? n : AVERROR_EOF;
}

static int64_t reader_seek(void *opaque, int64_t offset, int whence) {
    Decode *d = opaque;
    if (interrupted(d)) return AVERROR_EXIT;
    Reader *reader = &d->reader;
    whence &= ~AVSEEK_FORCE;
    int origin;
    switch (whence) {
    case SEEK_SET: origin = 0; break;
    case SEEK_CUR: origin = 1; break;
    case SEEK_END: origin = 2; break;
    case AVSEEK_SIZE: origin = 3; break;
    default: return AVERROR(EINVAL);
    }
    int64_t n = reader->seek(reader->source, offset, origin);
    return n >= 0 ? n : AVERROR(EIO);
}

static int open_custom_io(Decode *d, int (*read)(void *, uint8_t *, int),
                          int64_t (*seek)(void *, int64_t, int)) {
    d->format = avformat_alloc_context();
    uint8_t *buffer = av_malloc(32768);
    if (!d->format || !buffer) { av_free(buffer); return fail(d, "allocate custom I/O", AVERROR(ENOMEM)); }
    d->custom_io = avio_alloc_context(buffer, 32768, 0, d, read, NULL, seek);
    if (!d->custom_io) { av_free(buffer); return fail(d, "allocate custom I/O", AVERROR(ENOMEM)); }
    d->format->pb = d->custom_io;
    d->format->flags |= AVFMT_FLAG_CUSTOM_IO;
    d->format->interrupt_callback = (AVIOInterruptCB){ interrupted, d };
    arm_io(d);
    if (interrupted(d)) return fail(d, "open media reader", AVERROR_EXIT);
    // The custom AVIO supplies all bytes. Disallow demuxer-initiated nested URLs.
    AVDictionary *options = NULL;
    av_dict_set(&options, "protocol_whitelist", "", 0);
    int r = avformat_open_input(&d->format, NULL, NULL, &options);
    av_dict_free(&options);
    if (r < 0) return fail(d, "open media reader", r);
    return finish_open(d, 0, seek != NULL);
}

uint64_t redux_codec_open_reader(uint64_t handle, uint64_t cancel, int32_t seekable) {
    Reader *reader = (Reader *)(uintptr_t)handle;
    open_error[0] = 0;
    if (!reader || !reader->source || !reader->read || (seekable && !reader->seek)) return 0;
    Decode *d = calloc(1, sizeof(*d));
    if (!d) return 0;
    d->reader = *reader;
    d->cancel = (DecodeCancel *)(uintptr_t)cancel;
    atomic_init(&d->deadline, 0);
    atomic_init(&d->aac_replay_progress, 0);
    for (int i = 0; i < 3; i++) d->stream[i] = -1;
    if (open_custom_io(d, reader_read, seekable ? reader_seek : NULL) < 0) {
        snprintf(open_error, sizeof(open_error), "%s", d->error);
        redux_codec_close((uint64_t)(uintptr_t)d);
        return 0;
    }
    return (uint64_t)(uintptr_t)d;
}

uint64_t redux_codec_open_ranges(uint64_t handle, uint64_t cancel) {
    DecodeRanges *ranges = (DecodeRanges *)(uintptr_t)handle;
    Decode *d = calloc(1, sizeof(*d));
    open_error[0] = 0;
    if (!d || !ranges || !ranges->count) {
        free(d); redux_codec_ranges_free(handle);
        snprintf(open_error, sizeof(open_error), "media ranges are empty or allocation failed"); return 0;
    }
    d->ranges = ranges;
    d->cancel = (DecodeCancel *)(uintptr_t)cancel;
    atomic_init(&d->deadline, 0);
    atomic_init(&d->aac_replay_progress, 0);
    for (int i = 0; i < 3; i++) d->stream[i] = -1;
    arm_io(d);
    for (int i = 0; i < ranges->count; ++i) {
        if (interrupted(d)) { fail(d, "validate media ranges", AVERROR_EXIT); goto bad; }
        int r = open_range_file(d, i);
        if (r < 0) { fail(d, "open range file", r); goto bad; }
        int64_t size = avio_size(ranges->file);
        if (size < 0) { fail(d, "range file size", (int)size); goto bad; }
        DecodeRange *range = &ranges->items[i];
        if (range->offset > size || range->length > size - range->offset) { fail(d, "range exceeds file size", AVERROR(EINVAL)); goto bad; }
    }
    avio_closep(&ranges->file);
    ranges->file_index = -1;
    if (open_custom_io(d, range_read, range_seek) < 0) goto bad;
    return (uint64_t)(uintptr_t)d;
bad:
    snprintf(open_error, sizeof(open_error), "%s", d->error[0] ? d->error : "media ranges open failed");
    redux_codec_close((uint64_t)(uintptr_t)d);
    return 0;
}
uint64_t redux_codec_open_cancelable(uint64_t path, uint64_t cancel) { return redux_codec_open_mode(path, cancel, 0); }
uint64_t redux_codec_open(uint64_t path) { return redux_codec_open_cancelable(path, 0); }
int32_t redux_codec_hardware_eligible(uint64_t h) { return ctx(h)->hardware_eligible; }
int32_t redux_codec_hardware_enable(uint64_t h) {
    Decode *d = ctx(h);
    if (d->flic || !d->hardware_eligible || d->stream[0] < 0) return 0;
    AVCodecContext *replacement = NULL;
    d->hardware_allowed = 1;
    int r = open_decoder(d, d->stream[0], 1, &replacement);
    if (r < 0) { d->hardware_allowed = 0; return 0; }
    avcodec_free_context(&d->codec[0]);
    d->codec[0] = replacement;
    return 1;
}
uint64_t redux_codec_format_name(uint64_t h) {
    Decode *d = ctx(h);
    return d && d->format->iformat ? (uint64_t)(uintptr_t)d->format->iformat->name : 0;
}
int32_t redux_codec_attach_index(uint64_t h, uint64_t table, uint64_t count) {
    Decode *d = ctx(h);
    if (!d || d->custom_io || !d->hardware_eligible) return 0;
    arm_io(d);
    return !interrupted(d) && try_index(&d->source, d->format, (const int64_t *)(uintptr_t)table, count);
}
/* Returns selected stream kind 1..3, 0 at EOF, -1 on I/O error, 4 for ignored packet. */
int32_t redux_codec_read(uint64_t h) {
    Decode *d = ctx(h);
    av_packet_unref(d->packet);
    arm_io(d);
    if (interrupted(d)) return fail(d, "read packet", AVERROR_EXIT);
    int indexed = d->source.rows && d->source.replay >= d->source.seen;
    d->encoded_read_row=0;
    int r = read_packet(&d->source, d->format, d->packet);
    if (r >= 0 && indexed && d->source.cursor > 0 && d->source.cursor <= d->source.count)
        d->encoded_read_row=d->source.cursor;
    if (r == AVERROR_EOF) return 0;
    if (r < 0) return fail(d, "read packet", r);
    if (d->direct_mp4 && d->codec[1] && d->codec[1]->codec_id == AV_CODEC_ID_AAC && d->trim[0] == TRIM_AAC && d->trim[1] > 0 && d->packet->stream_index == d->stream[1]) {
        int64_t progress=atomic_load_explicit(&d->aac_replay_progress,memory_order_relaxed);
        int64_t next=redux_aac_replay_advance(progress,d->aac_replay_limit);
        if (next<0) return fail(d,"AAC replay limit",AVERROR_INVALIDDATA);
        atomic_store_explicit(&d->aac_replay_progress,next,memory_order_relaxed);
    }
    for (int i = 0; i < 3; i++) if (d->packet->stream_index == d->stream[i]) {
        if (i == 1 && d->radio) {
            int error = radio_attach_packet(d);
            if (error < 0) return fail(d, "radio metadata timing", error);
        }
        if (i == 2) {
            AVStream *s = d->format->streams[d->stream[2]];
            d->timestamp = d->packet->pts == AV_NOPTS_VALUE ? 0 : av_sat_sub64(av_rescale_q(d->packet->pts, s->time_base, (AVRational){1,1000}), origin_ms(d));
            d->packet_duration = av_rescale_q(d->packet->duration, s->time_base, (AVRational){1,1000});
            d->output_kind = 3;
        }
        return i + 1;
    }
    return 4;
}
int32_t redux_codec_send(uint64_t h, int32_t kind, int32_t drain) {
    Decode *d = ctx(h);
    if (kind == 1 && d->flic) {
        if (interrupted(d)) return fail(d, "send FLIC", AVERROR_EXIT);
        return flic_send(d, drain);
    }
    if (kind == 2 && d->unpack) {
        if (d->unpack_pending) return 1;
        if (!drain && d->source.restart_audio) {
            reset_audio_unpack(d);
            d->source.restart_audio = 0;
            swr_free(&d->swr);
            d->held_frame = 0;
        }
        d->unpack_pending = !drain;
        d->unpack_end = drain;
        return 0;
    }
    if (kind < 1 || kind > 2 || !d->codec[kind-1]) return 0;
    if (kind == 2 && !drain && d->source.restart_audio) {
        if (d->codec[1]->codec_id != AV_CODEC_ID_OPUS) return fail(d, "invalid audio link boundary", AVERROR_INVALIDDATA);
        AVCodecContext *replacement = NULL;
        int error = open_decoder(d, d->stream[1], 0, &replacement);
        if (error < 0) return fail(d, "start Opus link", error);
        avcodec_free_context(&d->codec[1]);
        d->codec[1] = replacement;
        d->source.restart_audio = 0;
        swr_free(&d->swr);
        d->held_frame = 0;
    }
    int r = avcodec_send_packet(d->codec[kind-1], drain ? NULL : d->packet);
    if (r == 0 && kind == 2 && !drain) {
        d->encoded_sent_row=d->encoded_read_row;
        d->encoded_sent_pts=d->packet->pts;
        d->encoded_sent_stream=d->packet->stream_index;
    }
    if (r == 0 && kind == 1 && !drain) remember_video_input(d);
    if (r == AVERROR(EAGAIN)) return 1;
    if (r == AVERROR_EOF) return 0;
    if (r == AVERROR_INVALIDDATA && kind == 2 && !drain) {
        if (d->codec[1]->codec_id == AV_CODEC_ID_APE) return fail(d, "send APE packet", r);
        fail(d, "send audio packet", r); return -2;
    }
    if (r < 0 && kind == 1 && d->codec[0]->hw_device_ctx) {
        d->hardware_active = 0;
        fail(d, "hardware video input", r);
        return -3;
    }
    return r < 0 ? fail(d, "send packet", r) : 0;
}
/* AVFrame::data points at the first display row even for bottom-up RGB.
 * Give Blood a slice starting at the lowest valid byte and a signed pitch. */
static int packed_pixels(AVFrame *f, int matrix, int range, uint8_t *output, int size) {
    const char *name;
    switch (f->format) {
    case AV_PIX_FMT_BGR24: name = "bgr24"; break;
    case AV_PIX_FMT_RGB24: name = "rgb24"; break;
    case AV_PIX_FMT_BGR0:  name = "bgr0"; break;
    case AV_PIX_FMT_BGRA:  name = "bgra"; break;
    case AV_PIX_FMT_YUYV422:
    case AV_PIX_FMT_UYVY422:
        if (matrix != AVCOL_SPC_BT709 && matrix != AVCOL_SPC_SMPTE170M &&
            matrix != AVCOL_SPC_BT470BG && matrix != AVCOL_SPC_UNSPECIFIED) return 0;
        name = f->format == AV_PIX_FMT_YUYV422 ? "yuy2" : "uyvy";
        break;
    default: return 0;
    }
    AVBufferRef *plane = av_frame_get_plane_buffer(f, 0);
    if (!plane || !f->data[0] || !f->linesize[0]) return 0;
    const int64_t offset = (int64_t)f->linesize[0] * (f->height - 1);
    uintptr_t start = (uintptr_t)plane->data, row = (uintptr_t)f->data[0];
    uint64_t total = offset < 0 ? (uint64_t)(-offset) : (uint64_t)offset;
    if (row < start || row - start >= plane->size || (offset < 0 && total > row - start)) return 0;
    size_t low = (size_t)(row - start) - (offset < 0 ? (size_t)total : 0);
    if (total >= plane->size - low) return 0;
    return redux_raw_pixel_convert((const uint8_t *)name, strlen(name), f->width, f->height,
        f->linesize[0], matrix == AVCOL_SPC_BT709 ? 709 : 601, range == AVCOL_RANGE_JPEG,
        plane->data + low, plane->size - low, output, (size_t)size) == 1;
}

/* Materialize the current decoded frame with the pre-existing conversion.
 * The lazy renderer uses it only if raw capture or GPU conversion fails. */
static int32_t materialize_video(Decode *d, AVFrame *f, int trc, int primaries, int matrix, int range) {
    int hdr = trc == AVCOL_TRC_SMPTE2084 || trc == AVCOL_TRC_ARIB_STD_B67;
    int r;
    int size = av_image_get_buffer_size(AV_PIX_FMT_BGRA, f->width, f->height, 1);
    if (size < 0) return fail(d, "video buffer size", size);
    if (redux_decoder_bgra_size(f->width, f->height) != size) return fail(d, "video buffer size", AVERROR(EINVAL));
    d->output = av_malloc(size);
    if (!d->output) return fail(d, "allocate video", AVERROR(ENOMEM));
    d->output_size = size;
    const AVPixFmtDescriptor *pixel_desc = av_pix_fmt_desc_get(f->format);
    int rgb_input = pixel_desc && (pixel_desc->flags & AV_PIX_FMT_FLAG_RGB);
    int hdr_policy = redux_decoder_hdr_policy(trc, primaries, matrix, rgb_input, f->width);
    if (hdr_policy == -1) return fail(d, "unsupported HDR primaries", AVERROR(ENOSYS));
    if (hdr_policy == -2) return fail(d, "unsupported HDR matrix", AVERROR(ENOSYS));
    if (hdr_policy == -3) return fail(d, "invalid HDR dimensions", AVERROR(EINVAL));
    d->packed_pixels = !hdr && packed_pixels(f, matrix, range, d->output, size);
    d->native_hdr = hdr && convert_hdr_planes(f, d->frame, trc, primaries, matrix, range, d->output, size);
    if (!d->packed_pixels && !d->native_hdr) {
    enum AVPixelFormat out_format = hdr ? AV_PIX_FMT_BGRA64LE : AV_PIX_FMT_BGRA;
    d->sws = sws_getCachedContext(d->sws, f->width, f->height, f->format, f->width, f->height, out_format, SWS_BILINEAR, NULL, NULL, NULL);
    if (!d->sws) return fail(d, "create scaler", AVERROR(EINVAL));
    uint8_t *target = d->output;
    if (hdr) {
        int hdr_size = av_image_get_buffer_size(AV_PIX_FMT_BGRA64LE, f->width, f->height, 1);
        if (hdr_size < 0) return fail(d, "HDR buffer size", hdr_size);
        av_fast_malloc(&d->hdr_pixels, &d->hdr_pixels_capacity, (size_t)hdr_size);
        if (!d->hdr_pixels) return fail(d, "allocate HDR pixels", AVERROR(ENOMEM));
        if (!d->hdr_lut) d->hdr_lut = av_malloc_array(139266, sizeof(*d->hdr_lut));
        if (!d->hdr_lut) return fail(d, "allocate HDR lookup table", AVERROR(ENOMEM));
        if (d->hdr_transfer != trc) {
            if (!redux_hdr_prepare(d->hdr_lut, 139266, (uint32_t)trc)) return fail(d, "prepare HDR lookup table", AVERROR(EINVAL));
            d->hdr_transfer = trc;
        }
        int coeff = matrix == AVCOL_SPC_BT709 ? SWS_CS_ITU709 : matrix == AVCOL_SPC_BT2020_NCL ? SWS_CS_BT2020 : primaries == AVCOL_PRI_BT2020 ? SWS_CS_BT2020 : SWS_CS_ITU709;
        const int *table = sws_getCoefficients(coeff);
        if (!rgb_input && sws_setColorspaceDetails(d->sws, table, range == AVCOL_RANGE_JPEG, table, 1, 0, 1 << 16, 1 << 16) < 0)
            return fail(d, "configure HDR colorspace", AVERROR(EINVAL));
        target = d->hdr_pixels;
    }
    uint8_t *planes[4] = {target}; int strides[4] = {f->width * (hdr ? 8 : 4)};
    r = sws_scale(d->sws, (const uint8_t *const *)f->data, f->linesize, 0, f->height, planes, strides);
    if (r != f->height) return fail(d, "scale frame", AVERROR(EINVAL));
    if (hdr && !redux_hdr_bgra64_lut(d->hdr_pixels, (size_t)size * 2, d->output, (size_t)size,
                                     (uint32_t)trc, (uint32_t)primaries, d->hdr_lut, 139266))
        return fail(d, "tone map HDR frame", AVERROR(EINVAL));
    }
    d->renderer_raw_only = 0;
    return 1;
}
int32_t redux_codec_raw_info(uint64_t h, int64_t *v, size_t n);
uint64_t redux_codec_raw_name(uint64_t h);
extern uint32_t redux_mpcvr_capture_info(const int64_t *, size_t, const uint8_t *, size_t);
int32_t redux_codec_renderer_lazy(uint64_t h, int32_t enabled) {
    Decode *d=ctx(h); if (!d || (enabled != 0 && enabled != 1)) return 0;
    d->renderer_lazy_video=enabled; return 1;
}
int32_t redux_codec_renderer_raw_only(uint64_t h) { Decode *d=ctx(h); return d ? d->renderer_raw_only : 0; }
int32_t redux_codec_materialize_video(uint64_t h) {
    Decode *d=ctx(h); if (!d || !d->renderer_raw_only || d->output_kind != 1 || !d->frame) return 0;
    AVFrame *f=d->frame->format == AV_PIX_FMT_D3D11 ? d->software_frame : d->frame;
    if (!f) return 0;
    int trc=redux_decoder_color_value(d->frame->color_trc,d->codec[0]->color_trc,AVCOL_TRC_UNSPECIFIED);
    int primaries=redux_decoder_color_value(d->frame->color_primaries,d->codec[0]->color_primaries,AVCOL_PRI_UNSPECIFIED);
    int matrix=redux_decoder_color_value(d->frame->colorspace,d->codec[0]->colorspace,AVCOL_SPC_UNSPECIFIED);
    int range=redux_decoder_color_value(d->frame->color_range,d->codec[0]->color_range,AVCOL_RANGE_UNSPECIFIED);
    return materialize_video(d,f,trc,primaries,matrix,range);
}

/* 1 output, 0 need input, 2 EOF, 3 already displayed, -3 hardware failure. */
int32_t redux_codec_receive(uint64_t h, int32_t kind) {
    Decode *d = ctx(h);
    d->encoded_output_row=0;
    if (kind < 1 || kind > 2 || (!d->codec[kind-1] && !(kind == 2 && d->unpack))) return 2;
    int r = 0;
    if (!(kind == 2 && d->held_frame)) {
        av_frame_unref(d->frame);
        r = kind == 1 && d->flic ? flic_receive(d) : kind == 2 && d->unpack ? audio_receive(d) : avcodec_receive_frame(d->codec[kind-1], d->frame);
    }
    if (r == AVERROR(EAGAIN)) return 0;
    if (kind == 1 && (r == 0 || r == AVERROR_EOF)) {
        int replay = replayed_frame(d, r == AVERROR_EOF);
        if (replay) return replay > 0 ? 3 : -1;
    }
    if (r == AVERROR_EOF) return 2;
    if (r == AVERROR_INVALIDDATA && kind == 2) {
        if (d->codec[1] && d->codec[1]->codec_id == AV_CODEC_ID_APE) return fail(d, "receive APE frame", r);
        fail(d, "receive audio frame", r); return -2;
    }
    if (r < 0) {
        if (kind == 1 && d->codec[0]->hw_device_ctx) {
            d->hardware_active = 0;
            fail(d, "hardware video output", r);
            return -3;
        }
        return fail(d, "receive frame", r);
    }
    AVFrame *f = d->frame;
    uint64_t encoded_candidate=kind==2 ? d->encoded_sent_row : 0;
    int64_t encoded_pts=d->encoded_sent_pts, encoded_skip=d->seek_skip;
    int32_t encoded_stream=d->encoded_sent_stream;
    if (kind==2) d->encoded_sent_row=0;
    AVStream *s = d->format->streams[d->stream[kind-1]];
    int timestamp_known = f->best_effort_timestamp != AV_NOPTS_VALUE;
    int64_t timestamp_value = timestamp_known ? av_rescale_q(f->best_effort_timestamp, s->time_base, (AVRational){1,1000}) : 0;
    d->timestamp = redux_decoder_timestamp(timestamp_value, timestamp_known ? origin_ms(d) : 0, timestamp_known);
    d->output_kind = kind;
    if (kind == 1) { d->renderer_raw_only = 0; d->output_size = 0; }
    av_freep(&d->output);
    if (kind == 1) {
        d->mpeg_clock_inferred = 0;
        if (!d->untimed_video && (d->codec[0]->codec_id == AV_CODEC_ID_MPEG2VIDEO ||
                                 d->codec[0]->codec_id == AV_CODEC_ID_MPEG1VIDEO)) {
            int missing = f->best_effort_timestamp == AV_NOPTS_VALUE;
            int64_t duration = av_rescale_q(f->duration, s->time_base, (AVRational){1,1000});
            int64_t pts = redux_picture_mpeg_clock(d->mpeg_clock, 3,
                                                   missing ? INT64_MIN : d->timestamp, duration);
            if (missing && pts != INT64_MIN) {
                d->timestamp = pts;
                d->mpeg_clock_inferred = 1;
            }
        }
        if (d->untimed_video) {
            AVRational fps = s->avg_frame_rate;
            d->timestamp = redux_direct_frame_time(d->display_ordinal, fps.num, fps.den, 1000);
            if (d->timestamp < 0) return fail(d, "invalid video frame rate", AVERROR_INVALIDDATA);
        }
        int hardware_frame = f->format == AV_PIX_FMT_D3D11;
        /* Read metadata before a D3D11 download: transfer_data copies pixels,
           not necessarily frame properties. Frame values override codec tags. */
        int trc = redux_decoder_color_value(f->color_trc, d->codec[0]->color_trc, AVCOL_TRC_UNSPECIFIED);
        int primaries = redux_decoder_color_value(f->color_primaries, d->codec[0]->color_primaries, AVCOL_PRI_UNSPECIFIED);
        int matrix = redux_decoder_color_value(f->colorspace, d->codec[0]->colorspace, AVCOL_SPC_UNSPECIFIED);
        int range = redux_decoder_color_value(f->color_range, d->codec[0]->color_range, AVCOL_RANGE_UNSPECIFIED);
        int hdr = trc == AVCOL_TRC_SMPTE2084 || trc == AVCOL_TRC_ARIB_STD_B67;
        int keyframe = (f->flags & AV_FRAME_FLAG_KEY) && f->best_effort_timestamp != AV_NOPTS_VALUE;
        int pts_known = f->best_effort_timestamp != AV_NOPTS_VALUE;
        if (hardware_frame) {
            av_frame_unref(d->software_frame);
            r = av_hwframe_transfer_data(d->software_frame, f, 0);
            if (r < 0) { d->hardware_active = 0; fail(d, "hardware video transfer", r); return -3; }
            f = d->software_frame;
        }
        if (f->width <= 0 || f->height <= 0 || f->width > INT_MAX / 4) return fail(d, "invalid video dimensions", AVERROR(EINVAL));
        d->width = f->width; d->height = f->height;
        int64_t raw_info[42];
        const char *raw_name = NULL;
        int lazy = d->renderer_lazy_video && redux_codec_raw_info(h, raw_info, 42) == 1 &&
                   (raw_name = (const char *)(uintptr_t)redux_codec_raw_name(h)) != NULL &&
                   redux_mpcvr_capture_info(raw_info, 42, (const uint8_t *)raw_name, strlen(raw_name)) == 1;
        if (lazy) {
            d->output_size = 0; d->renderer_raw_only = 1; d->native_hdr = 0; d->packed_pixels = 0;
        } else if (materialize_video(d, f, trc, primaries, matrix, range) < 0) { return -1; }
        remember_video_output(d, keyframe, d->frame->best_effort_timestamp);
        if (d->untimed_video) ++d->display_ordinal;
        d->hardware_active = hardware_frame;
        d->video_key = keyframe;
        d->video_pts_known = pts_known;
        if (keyframe) {
            int seen = 0;
            for (int i = 0; i < d->keyframe_count; ++i) if (d->keyframes[i] == d->timestamp) { seen = 1; break; }
            if (!seen) {
            if (d->keyframe_count == d->keyframe_capacity) {
                int capacity = d->keyframe_capacity > INT_MAX / 2 ? d->keyframe_capacity : (d->keyframe_capacity ? d->keyframe_capacity * 2 : 64);
                if (capacity > d->keyframe_capacity && capacity < INT_MAX / (int)sizeof(int64_t)) {
                    int64_t *values = av_realloc_array(d->keyframes, capacity, sizeof(*values));
                    if (values) { d->keyframes = values; d->keyframe_capacity = capacity; }
                }
            }
            if (d->keyframe_count < d->keyframe_capacity) d->keyframes[d->keyframe_count++] = d->timestamp;
            }
        }
    } else {
        if (d->radio && (r = radio_frame(d, f)) < 0) return fail(d, "radio metadata", r);
        if (d->seek_skip && !d->unpack) {
            int channels = f->ch_layout.nb_channels;
            int bytes = av_get_bytes_per_sample(f->format);
            int planar = av_sample_fmt_is_planar(f->format);
            if (d->seek_skip < 0 || d->seek_skip >= f->nb_samples || channels < 1 || channels > 64 || bytes < 1 || !f->extended_data)
                return fail(d, "invalid WavPack seek frame", AVERROR_INVALIDDATA);
            r = av_frame_make_writable(f);
            if (r < 0) return fail(d, "prepare WavPack seek frame", r);
            size_t stride = (size_t)bytes * (planar ? 1 : (size_t)channels);
            size_t shift = (size_t)d->seek_skip * stride;
            size_t keep = (size_t)(f->nb_samples - d->seek_skip) * stride;
            for (int plane = 0; plane < (planar ? channels : 1); ++plane) {
                if (!f->extended_data[plane]) return fail(d, "invalid WavPack seek plane", AVERROR_INVALIDDATA);
                memmove(f->extended_data[plane], f->extended_data[plane] + shift, keep);
            }
            f->nb_samples -= (int)d->seek_skip; d->seek_skip = 0;
        }
        /* Preserve channels through resampling when the Blood mixer supports them. */
        AVChannelLayout stereo = AV_CHANNEL_LAYOUT_STEREO;
        int audio_policy = redux_decoder_audio_format_policy(f->sample_rate, f->nb_samples, f->ch_layout.nb_channels,
            (int32_t)d->trim[0], s->codecpar->sample_rate, f->format == AV_SAMPLE_FMT_FLT,
            d->trim[0] != TRIM_AAC || f->sample_rate <= 0 || f->nb_samples < 0 || f->ch_layout.nb_channels <= 0 ||
            f->sample_rate != s->codecpar->sample_rate || av_channel_layout_compare(&f->ch_layout, &s->codecpar->ch_layout) == 0);
        if (audio_policy == -1) return fail(d, "invalid audio format", AVERROR(EINVAL));
        if (audio_policy == -2) return fail(d, "FLAC seek format changed", AVERROR_INVALIDDATA);
        if (audio_policy == -3) return fail(d, "AAC seek format changed", AVERROR_INVALIDDATA);
        if (d->swr && (d->audio_format != f->format || d->audio_rate != f->sample_rate || av_channel_layout_compare(&d->audio_layout, &f->ch_layout) != 0)) {
            d->held_frame = 1;
            r = redux_codec_flush_audio(h);
            if (r != 0) return r;
            swr_free(&d->swr);
        }
        d->held_frame = 0;
        if (!d->swr) {
            av_channel_layout_uninit(&d->audio_layout);
            r = av_channel_layout_copy(&d->audio_layout, &f->ch_layout);
            if (r < 0) return fail(d, "copy channel layout", r);
            d->audio_format = f->format;
            d->audio_rate = f->sample_rate;
            d->audio_mix_channels = 0;
            int n = f->ch_layout.nb_channels;
            if (n > 2 && n <= 9) {
                int32_t channels[9];
                for (int i = 0; i < n; ++i) channels[i] = av_channel_layout_channel_from_index(&f->ch_layout, i);
                if (redux_mixer_matrix(channels, (size_t)n, d->audio_matrix, (size_t)n * 2, 1.0f, 1.0f, 1.0f, 0))
                    d->audio_mix_channels = n;
            }
            const AVChannelLayout *out_layout = d->audio_mix_channels ? &f->ch_layout : &stereo;
            r = swr_alloc_set_opts2(&d->swr, out_layout, AV_SAMPLE_FMT_FLT, 48000, &f->ch_layout, f->format, f->sample_rate, 0, NULL);
            if (r >= 0 && d->swr) r = swr_init(d->swr);
            else if (r >= 0) r = AVERROR(ENOMEM);
            if (r < 0 && d->audio_mix_channels) {
                swr_free(&d->swr);
                d->audio_mix_channels = 0;
                r = swr_alloc_set_opts2(&d->swr, &stereo, AV_SAMPLE_FMT_FLT, 48000, &f->ch_layout, f->format, f->sample_rate, 0, NULL);
                if (r >= 0 && d->swr) r = swr_init(d->swr);
                else if (r >= 0) r = AVERROR(ENOMEM);
            }
            if (r < 0) return fail(d, "initialize resampler", r);
        }
        int64_t delayed = swr_get_delay(d->swr, f->sample_rate);
        d->timestamp = redux_decoder_timestamp(d->timestamp, av_rescale(delayed, 1000, f->sample_rate), 1);
        int samples = swr_get_out_samples(d->swr, f->nb_samples);
        r = convert_audio(d, (const uint8_t **)f->extended_data, f->nb_samples, samples);
        if (r < 0) return -1;
        if (d->trim[0]) {
            if (!redux_decoder_audio_trim_valid((int32_t)d->trim[0], f->sample_rate, f->ch_layout.nb_channels))
                return fail(d, "audio seek format changed", AVERROR_INVALIDDATA);
            r = trim_converted(d, r);
            if (r <= 0) return r;
        } else d->audio_end = redux_decoder_audio_end(d->timestamp, av_rescale(r, 1000, 48000));
        if (d->compressed_replay_before > 0) {
            if (d->audio_end <= d->compressed_replay_before) { d->output_size=0; return 0; }
            d->compressed_replay_before=0;
        }
        if (d->initial_audio_goal) return initial_audio_append(d,0);
        if (encoded_candidate) {
            const int64_t facts[] = {encoded_lease_live(d),encoded_stream,d->stream[1],encoded_pts,
                f->best_effort_timestamp,f->sample_rate,delayed,d->trim[0],encoded_skip,
                d->initial_audio_goal,f->nb_samples,r};
            if (redux_bitstream_frame_provenance(facts,sizeof(facts)/sizeof(facts[0])))
                d->encoded_output_row=encoded_candidate;
        }
    }
    return 1;
}
static int seek_ts_preroll(Decode *d, int64_t target) {
    int r = av_seek_frame(d->format, -1, 0, AVSEEK_FLAG_BYTE);
    if (r < 0) return r;
    AVPacket *packet = av_packet_alloc();
    if (!packet) return AVERROR(ENOMEM);
    AVStream *stream = d->format->streams[d->stream[0]];
    int64_t best = 0;
    for (;;) {
        if (interrupted(d)) { r = AVERROR_EXIT; break; }
        r = av_read_frame(d->format, packet);
        if (r < 0) break;
        if (packet->stream_index == d->stream[0] && (packet->flags & AV_PKT_FLAG_KEY) && packet->pts != AV_NOPTS_VALUE) {
            int after = av_compare_ts(packet->pts, stream->time_base, target, AV_TIME_BASE_Q) > 0;
            if (!after && packet->pos >= 0) best = packet->pos;
            av_packet_unref(packet);
            if (after) { r = 0; break; }
        } else av_packet_unref(packet);
    }
    av_packet_free(&packet);
    if (r < 0 && r != AVERROR_EOF) return r;
    if (interrupted(d)) return AVERROR_EXIT;
    return av_seek_frame(d->format, -1, best, AVSEEK_FLAG_BYTE | AVSEEK_FLAG_BACKWARD);
}
#include "mpa_priming.h"

extern int32_t redux_seek_valid(int64_t, int64_t);
extern int32_t redux_seek_trim_flac(int64_t, int64_t);
extern int32_t redux_seek_reset(int32_t, int32_t, int32_t, int32_t);
extern int32_t redux_seek_mode(int32_t, int32_t, int32_t, int32_t, int32_t, int32_t, int32_t);
extern int32_t redux_seek_route(int64_t, int32_t, int32_t, int32_t);
extern int32_t redux_seek_restart(int64_t, int32_t, int32_t, int64_t);
extern int32_t redux_seek_ima4(int32_t, int32_t, int32_t, int32_t, int32_t, int64_t, int32_t);

static int seek_media(uint64_t h, int64_t ms, int scan_ts) {
    Decode *d = ctx(h);
    int64_t start = d->format->start_time == AV_NOPTS_VALUE ? 0 : d->format->start_time;
    if (!redux_seek_valid(ms, start)) return fail(d, "seek", AVERROR(EINVAL));
    arm_io(d);
    if (interrupted(d)) return fail(d, "seek", AVERROR_EXIT);
    int64_t target = ms * 1000 + start;
    // Some codecs retain synthesis state across avcodec_flush_buffers. A
    // rewind through a complete index must reproduce a fresh stream exactly.
    AVCodecContext *restart = NULL;
    if (redux_seek_restart(ms, d->source.rows != NULL, d->codec[1] != NULL, -1) == 1) {
        int error = open_decoder(d, d->stream[1], 0, &restart);
        if (error < 0) return fail(d, "restart audio decoder", error);
    }
    // Video must start at an earlier random-access point so presentation can
    // discard preroll. An unbounded maximum lets demuxers choose a later GOP.
    // Retain the existing exact-seek behavior for audio-only sources.
    enum AVCodecID video = d->codec[0] ? d->codec[0]->codec_id : AV_CODEC_ID_NONE;
    enum AVCodecID audio = d->codec[1] ? d->codec[1]->codec_id : AV_CODEC_ID_NONE;
    int mode = redux_seek_mode(video == AV_CODEC_ID_MPEG1VIDEO || video == AV_CODEC_ID_MPEG2VIDEO,
        audio == AV_CODEC_ID_TRUEHD || audio == AV_CODEC_ID_MLP, audio == AV_CODEC_ID_APE,
        d->unpack == 4 && d->stream[1] >= 0 && d->format->streams[d->stream[1]]->codecpar->sample_rate == 48000,
        d->source.rows != NULL, d->format->iformat != NULL, video != AV_CODEC_ID_NONE);
    int64_t sample = 0;
    int64_t resample_plan[3] = {0, 0, 0};
    int64_t packet = flac_resampled_seek_packet(d, ms, resample_plan);
    if (packet == -2) { avcodec_free_context(&restart); return fail(d, "invalid FLAC seek index", AVERROR_INVALIDDATA); }
    int resampled = redux_seek_trim_flac(packet, resample_plan[0]);
    if (packet >= 0) sample = resample_plan[0];
    else packet = flac_seek_packet(d, ms, &sample);
    int64_t trim[5] = {0};
    int64_t aac_limit=0;
    int64_t aac_start=mp4_aac_seek_start(d,ms,trim,&aac_limit);
    if (aac_start == -2) { avcodec_free_context(&restart); return fail(d,"AAC seek planning",AVERROR_EXIT); }
    const size_t old_cursor=d->source.cursor, old_video_start=d->source.video_start, old_audio_start=d->source.audio_start;
    const int old_video=d->source.video, old_audio=d->source.audio;
    int64_t compressed_first=-1, compressed_before=0;
    int compressed=compressed_replay_prepare(d,ms,&compressed_first,&compressed_before);
    if (compressed < 0) { avcodec_free_context(&restart); return fail(d,"compressed seek planning",AVERROR_EXIT); }
    if (compressed > 0) {
        // Single-stream output starts at its decoded presentation origin.
        // Trim converted frames after replay, retaining exact sample phase.
        if (!d->codec[0] && d->format->nb_streams == 1 &&
            !redux_bitstream_seek_whole(encoded_lease_live(d), d->encoded_lease ? d->encoded_lease->codec : 0)) {
            if (!redux_sample_trim_plan(trim,5,TRIM_AAC,ms,0,INT64_MAX)) {
                avcodec_free_context(&restart); return fail(d,"compressed seek clock",AVERROR_INVALIDDATA);
            }
            compressed_before=0;
        }
        int error=open_decoder(d,d->stream[1],0,&restart);
        if (error < 0) return fail(d,"restart compressed audio",error);
    }
    if (redux_seek_restart(ms, d->source.rows != NULL, d->codec[1] != NULL, aac_start) == 2) {
        int error=open_decoder(d,d->stream[1],0,&restart);
        if (error < 0) return fail(d,"restart MP4 AAC",error);
    }
    int64_t seek_skip = 0;
    if (packet < 0) {
        int64_t pcm = pcm_seek_packet(d, ms, trim, &seek_skip);
        if (pcm == -2) { avcodec_free_context(&restart); return fail(d, "invalid PCM seek index", AVERROR_INVALIDDATA); }
        if (pcm >= 0) packet = pcm;
    }
    if (packet < 0) {
        int64_t tta = tta_resampled_seek_packet(d, ms, trim, &seek_skip);
        if (tta == -2) { avcodec_free_context(&restart); return fail(d, "invalid TTA seek index", AVERROR_INVALIDDATA); }
        if (tta >= 0) packet = tta;
    }
    if (packet < 0) packet = wavpack_seek_packet(d, ms, trim);
    if (packet < 0) {
        int64_t wv = wavpack_resampled_seek_packet(d, ms, trim, &seek_skip);
        if (wv == -2) { avcodec_free_context(&restart); return fail(d, "invalid WavPack seek index", AVERROR_INVALIDDATA); }
        if (wv >= 0) packet = wv;
    }
    if (packet < 0) {
        int64_t alac = mp4_alac_seek_packet(d, ms, trim, &seek_skip);
        if (alac == -2) { avcodec_free_context(&restart); return fail(d, "invalid ALAC seek index", AVERROR_INVALIDDATA); }
        if (alac >= 0) packet = alac;
    }

    if (d->unpack == 2) {
        int64_t bounds[2] = {0};
        int64_t adpcm = adpcm_wav_seek_packet(d, ms, bounds);
        if (adpcm == -2 || (adpcm >= 0 &&
            !redux_sample_trim_plan(trim, 5, TRIM_ADPCM, ms, bounds[0], bounds[1]))) {
            avcodec_free_context(&restart);
            return fail(d, "invalid ADPCM seek grid", AVERROR_INVALIDDATA);
        }
        if (adpcm >= 0) packet = adpcm;
    }
    if (redux_seek_ima4(d->unpack, d->source.rows != NULL, d->format->nb_streams,
        d->format->iformat != NULL, d->stream[1], d->format->start_time,
        d->format->nb_streams ? d->format->streams[0]->codecpar->sample_rate : 0))
        packet = redux_ima4_seek_index(d->source.rows, d->source.count * INDEX_WORDS, ms, trim, 5);
    int route = redux_seek_route(packet, d->source.rows != NULL, scan_ts, d->codec[0] != NULL);
    int r = route == 0 ? 0
        : route == 1 ? seek_index(&d->source, d->stream, target, mode)
        : route == 2 ? seek_ts_preroll(d, target) : route == 3
        ? avformat_seek_file(d->format, -1, INT64_MIN, target, target, AVSEEK_FLAG_BACKWARD)
        : avformat_seek_file(d->format, -1, INT64_MIN, target, INT64_MAX, 0);
    if (r < 0) { avcodec_free_context(&restart); return fail(d, "seek", r); }
    if (packet >= 0) {
        d->source.video = -1;
        d->source.audio = 0;
        d->source.cursor = d->source.audio_start = (size_t)packet;
    }
    if (aac_start >= 0) {
        d->source.audio=d->stream[1];
        d->source.audio_start=(size_t)aac_start;
        if (d->source.cursor>(size_t)aac_start) d->source.cursor=(size_t)aac_start;
    }
    if (compressed_first >= 0) {
        d->source.audio=d->stream[1];
        d->source.audio_start=(size_t)compressed_first;
        if (d->source.cursor>(size_t)compressed_first) d->source.cursor=(size_t)compressed_first;
    }

    if (audio == AV_CODEC_ID_APE && d->source.rows && !d->format->iformat && !d->codec[0] &&
        d->codec[1]->sample_rate == 48000 && d->codec[1]->ch_layout.nb_channels == 2) {
        uint64_t first = 0, total = 0;
        for (size_t i=0; i<d->source.count; ++i) {
            const int64_t *row=d->source.rows+i*INDEX_WORDS;
            if (row[0] != d->stream[1] || row[2] < 8 || !row[1]) { avcodec_free_context(&restart); return fail(d,"invalid APE seek index",AVERROR_INVALIDDATA); }
            uint32_t count=AV_RL32((const uint8_t *)(uintptr_t)row[1]);
            if (!count || count > 294912 || total > 1179648-count) { avcodec_free_context(&restart); return fail(d,"invalid APE seek count",AVERROR_INVALIDDATA); }
            if (i < d->source.cursor) first += count;
            total += count;
        }
        if (!redux_sample_trim_plan(trim, 5, TRIM_APE, ms, (int64_t)first, (int64_t)total)) {
            avcodec_free_context(&restart); return fail(d, "invalid APE seek position", AVERROR_INVALIDDATA);
        }
    }
    if (d->unpack == 4 && d->source.rows && !d->format->iformat && !d->codec[0] &&
        d->format->nb_streams == 1 && d->stream[1] == 0) {
        const AVCodecParameters *p=d->format->streams[0]->codecpar;
        if (p->sample_rate == 48000 && p->extradata && p->extradata_size == 22) {
            if (d->source.cursor >= d->source.count || ms > INT64_MAX/48) { avcodec_free_context(&restart); return fail(d,"invalid TTA seek",AVERROR_INVALIDDATA); }
            const int64_t *row=d->source.rows+d->source.cursor*INDEX_WORDS;
            if (row[0] != 0 || row[3] < 0) { avcodec_free_context(&restart); return fail(d,"invalid TTA seek index",AVERROR_INVALIDDATA); }
            int64_t first=av_rescale_q(row[3],AV_TIME_BASE_Q,(AVRational){1,48000});
            if (!redux_sample_trim_plan(trim, 5, TRIM_TTA, ms, first, AV_RL32(p->extradata+14))) {
                avcodec_free_context(&restart); return fail(d,"invalid TTA seek position",AVERROR_INVALIDDATA);
            }
        }
    }
    d->flac_sample = sample;
    if (resampled && !redux_sample_trim_plan(trim, 5, TRIM_FLAC, ms,
          resample_plan[2] - resample_plan[1], resample_plan[2])) {
        avcodec_free_context(&restart); return fail(d, "invalid FLAC seek clock", AVERROR_INVALIDDATA);
    }
    if (!restart && ms > 0) {
        int prime = mpa_prepare_seek(d, &restart);
        if (prime < 0) return fail(d, "prime MP3 seek", prime);
    }
    if (interrupted(d)) {
        if (aac_start >= 0 || compressed_first >= 0) {
            d->source.cursor=old_cursor; d->source.video_start=old_video_start; d->source.audio_start=old_audio_start;
            d->source.video=old_video; d->source.audio=old_audio;
        }
        flic_abort_seek(d); avcodec_free_context(&restart); return fail(d, "seek", AVERROR_EXIT);
    }
    av_freep(&d->initial_audio); d->initial_audio_bytes=0;
    d->initial_audio_goal=redux_compressed_preroll_frames(d->source.rows != NULL,
        audio == AV_CODEC_ID_MP3 ? 3 : 0, d->format->nb_streams, d->codec[0] != NULL, ms);
    if (d->initial_audio_goal) {av_freep(&d->output);d->output_size=0;}
    d->encoded_read_row=d->encoded_sent_row=d->encoded_output_row=0;
    d->seek_skip = seek_skip;
    d->compressed_replay_before = compressed_before;
    memcpy(d->trim, trim, sizeof(trim));
    d->aac_replay_limit=aac_start>=0 ? aac_limit : 0;
    atomic_store_explicit(&d->aac_replay_progress,0,memory_order_relaxed);
    release_prefix(&d->source);
    d->source.started = 1;
    // A stream with no index timestamps always seeks to its first packet.
    d->display_ordinal = 0;
    memset(d->mpeg_clock, 0, sizeof(d->mpeg_clock));
    d->mpeg_clock_inferred = 0;
    clear_history(d);
    int reset = redux_seek_reset(restart != NULL, d->codec[0] != NULL, d->codec[1] != NULL, d->flic != NULL);
    if (reset & 1) avcodec_flush_buffers(d->codec[0]);
    flic_reset(d->flic);
    if (reset & 2) {
        int r = flic_prime_seek(d, ms);
        if (r < 0) {
            flic_abort_seek(d);
            avcodec_free_context(&restart);
            return fail(d, "FLIC seek preroll", r);
        }
    }
    reset_audio_unpack(d);
    r = prime_ima4_seek(d);
    if (r < 0) { avcodec_free_context(&restart); return fail(d, "IMA4 seek priming", r); }
    if (reset & 4) { avcodec_free_context(&d->codec[1]); d->codec[1] = restart; }
    else if (reset & 8) avcodec_flush_buffers(d->codec[1]);
    swr_free(&d->swr);
    d->held_frame = 0;
    d->hardware_active = 0;
    av_packet_unref(d->packet);
    memset(d->state, 0, sizeof(d->state));
    return 0;
}
int32_t redux_codec_seek(uint64_t h, int64_t ms) { return seek_media(h, ms, 0); }
int32_t redux_codec_seek_ts_preroll(uint64_t h, int64_t ms) { return seek_media(h, ms, 1); }
/* The HTTP protocol owns these options. Copy immediately on the decoder
 * thread so a later read cannot invalidate a title held by the GUI. */
int32_t redux_codec_icy(uint64_t h, int32_t packet, uint64_t out, int32_t limit) {
    Decode *d = ctx(h);
    if (!d || !d->format || !d->format->pb || !out || limit <= 0 || limit > 16384) return 0;
    uint8_t *value = NULL;
    if (packet && d->radio) {
        AVBufferRef *tag = d->radio->presented;
        if (!tag || tag->size > (size_t)limit) return 0;
        memcpy((void *)(uintptr_t)out, tag->data, tag->size);
        return (int32_t)tag->size;
    }
    const char *key = packet ? "icy_metadata_packet" : "icy_metadata_headers";
    int error = av_opt_get(d->network_io ? d->network_io : d->format->pb, key, AV_OPT_SEARCH_CHILDREN, &value);
    size_t n = error >= 0 && value ? strnlen((const char *)value, (size_t)limit + 1) : 0;
    if (n > (size_t)limit) n = 0;
    if (n) memcpy((void *)(uintptr_t)out, value, n);
    av_free(value);
    return (int32_t)n;
}
int64_t redux_codec_info(uint64_t h, int32_t key) {
    Decode *d = ctx(h);
    switch (key) {
    case 0: return d->format->duration == AV_NOPTS_VALUE ? -1 : d->format->duration / 1000;
    case 1: return d->codec[0] ? d->codec[0]->width : 0;
    case 2: return d->codec[0] ? d->codec[0]->height : 0;
    case 3: return d->timestamp;
    case 4: return d->width;
    case 5: return d->height;
    case 6: return d->packet_duration;
    case 7: return d->stream[2];
    case 8: case 9: case 10: return d->stream[key - 8];
    case 11: case 12: {
        if (d->stream[0] < 0) return 0;
        AVStream *s = d->format->streams[d->stream[0]];
        AVRational sar = av_guess_sample_aspect_ratio(d->format, s, NULL);
        return key == 11 ? sar.num : sar.den;
    }
    case 13: case 14: {
        if (d->stream[0] < 0) return 0;
        AVStream *s = d->format->streams[d->stream[0]];
        AVRational fps = av_guess_frame_rate(d->format, s, NULL);
        return key == 13 ? fps.num : fps.den;
    }
    case 15: return d->hardware_active;
    case 16: return d->video_key;
    case 17: return d->video_pts_known;
    case 18: return origin_ms(d);
    case 19: return d->swr ? d->audio_mix_channels : 0;
    case 20: return d->codec[0] && d->format->iformat && strcmp(d->format->iformat->name, "mpegts") == 0;
    case 21: return !(d->frame->flags & AV_FRAME_FLAG_INTERLACED) ? 0 :
                    (d->frame->flags & AV_FRAME_FLAG_TOP_FIELD_FIRST) ? 1 : 2;
    case 22: return d->stream[0] >= 0 && d->frame->duration > 0 ?
        av_rescale_q(d->frame->duration, d->format->streams[d->stream[0]]->time_base, (AVRational){1,1000}) : 0;
    case 23: return d->unpack;
    case 24: return d->source.rows || (d->format->pb && (d->format->pb->seekable & AVIO_SEEKABLE_NORMAL));
    case 25: return d->packed_pixels;
    case 26: return d->untimed_video || d->mpeg_clock_inferred;
    case 27: return d->flic != NULL;
    case 28: return d->native_hdr;
    case 29: return d->frame && (d->frame->flags & AV_FRAME_FLAG_KEY) != 0;
    default: return 0;
    }
}
int64_t redux_codec_keyframe(uint64_t h, int32_t index) {
    Decode *d = ctx(h);
    if (index == -1) return d->keyframe_count;
    return index >= 0 && index < d->keyframe_count ? d->keyframes[index] : 0;
}
uint64_t redux_codec_data(uint64_t h) { Decode *d = ctx(h); return (uint64_t)(uintptr_t)(d->output_kind == 3 ? d->packet->data : d->output); }
int64_t redux_codec_size(uint64_t h) { Decode *d = ctx(h); return d->output_kind == 3 ? d->packet->size : d->output_size; }
uint64_t redux_codec_error(uint64_t h) { return (uint64_t)(uintptr_t)ctx(h)->error; }
int64_t redux_codec_aac_replay_progress(uint64_t h) {
    Decode *d=ctx(h);
    return d ? atomic_load_explicit(&d->aac_replay_progress,memory_order_relaxed) : -1;
}

int32_t redux_codec_state(uint64_t h, int32_t key) { return key >= 0 && key < 10 ? ctx(h)->state[key] : 0; }
void redux_codec_set_state(uint64_t h, int32_t key, int32_t value) { if (key >= 0 && key < 10) ctx(h)->state[key] = value; }

int32_t redux_codec_select(uint64_t h, int32_t kind, int32_t index) {
    Decode *d = ctx(h);
    if (kind < 1 || kind > 3 || index < -1 || index >= (int)d->format->nb_streams) return fail(d, "select stream", AVERROR(EINVAL));
    enum AVMediaType types[] = {AVMEDIA_TYPE_VIDEO, AVMEDIA_TYPE_AUDIO, AVMEDIA_TYPE_SUBTITLE};
    if (index >= 0 && d->format->streams[index]->codecpar->codec_type != types[kind-1]) return fail(d, "select stream type", AVERROR(EINVAL));
    AVCodecContext *replacement = NULL;
    struct FlicVideo *flic_replacement = NULL;
    if (kind == 1 && index >= 0 && d->source.rows && !d->format->iformat &&
        d->format->streams[index]->codecpar->codec_id == AV_CODEC_ID_FLIC) {
        arm_io(d);
        flic_replacement = flic_prepare(d,index);
        if (interrupted(d)) { flic_free(&flic_replacement); return fail(d, "preflight FLIC", AVERROR_EXIT); }
    }
    int route = kind == 2 ? audio_route(d,index) : 0;
    if (kind < 3 && index >= 0 && !route) {
        int r = open_decoder(d, index, kind == 1, &replacement);
        if (r < 0) { avcodec_free_context(&replacement); flic_free(&flic_replacement); return fail(d, "open decoder", r); }
    }
    if (kind == 1) { flic_free(&d->flic); d->flic=flic_replacement; }
    if (kind < 3) { avcodec_free_context(&d->codec[kind-1]); d->codec[kind-1] = replacement; }
    d->stream[kind-1] = index;
    if (kind == 3) return 0;
    if (kind == 2) {
        d->aac_replay_limit=0;
        atomic_store_explicit(&d->aac_replay_progress,0,memory_order_relaxed);
        d->unpack = route;
        d->encoded_read_row=d->encoded_sent_row=d->encoded_output_row=0;
        d->flac_sample = 0;
        d->seek_skip = 0;
        d->compressed_replay_before = 0;
        av_freep(&d->initial_audio); d->initial_audio_bytes=0; d->initial_audio_goal=0;
        memset(d->trim, 0, sizeof(d->trim));
        reset_audio_unpack(d);
        swr_free(&d->swr);
        d->held_frame = 0;
    } else {
        clear_history(d);
        d->keyframe_count = 0; d->hardware_active = 0; d->display_ordinal = 0;
        memset(d->mpeg_clock, 0, sizeof(d->mpeg_clock));
        d->mpeg_clock_inferred = 0;
    }
    // A replacement context is already empty. The other decoder can still
    // hold delayed B pictures / audio and must keep its pending input.
    if (d->state[3] == kind) av_packet_unref(d->packet);
    return 0;
}
int64_t redux_codec_track_info(uint64_t h, int32_t index, int32_t key) {
    Decode *d = ctx(h);
    if (key == 0) return d->format->nb_streams;
    if (index < 0 || index >= (int)d->format->nb_streams) return -1;
    AVStream *s = d->format->streams[index];
    if (key == 1) {
        if (s->codecpar->codec_type == AVMEDIA_TYPE_VIDEO) return 1;
        if (s->codecpar->codec_type == AVMEDIA_TYPE_AUDIO) return 2;
        if (s->codecpar->codec_type == AVMEDIA_TYPE_SUBTITLE) return 3;
    }
    if (key == 2) return s->avg_frame_rate.num;
    if (key == 3) return s->avg_frame_rate.den;
    if (key == 4) return !!(s->disposition & AV_DISPOSITION_FORCED) |
                        (!!(s->disposition & AV_DISPOSITION_DEFAULT) << 1);
    if (key == 5) return s->codecpar->extradata_size;
    if (key == 6) return s->id;
    if (key == 7) return s->codecpar->codec_tag;
    if (key == 8) {
        const AVPacketSideData *matrix = av_packet_side_data_get(
            s->codecpar->coded_side_data, s->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
        if (!matrix || matrix->size < 9 * sizeof(int32_t)) return 0;
        // libavutil reports counterclockwise degrees. The player rotates clockwise.
        double angle = -av_display_rotation_get((const int32_t *)matrix->data);
        if (!(angle >= -180.0 && angle <= 180.0)) return 0;
        return (int64_t)(angle * 1000.0);
    }
    if (key == 9) return s->codecpar->width;
    if (key == 10) return s->codecpar->height;
    if (key == 11) return s->codecpar->sample_rate;
    if (key == 12) return s->codecpar->ch_layout.nb_channels;
    if (key == 13) return s->codecpar->bits_per_raw_sample;
    if (key == 14) return s->codecpar->bits_per_coded_sample;
    if (key == 15) return s->codecpar->bit_rate;
    return 0;
}
int64_t redux_codec_program_info(uint64_t h, int32_t program, int32_t key) {
    AVFormatContext *f = ctx(h)->format;
    if (key == -1) return f->nb_programs;
    if (program < 0 || (unsigned)program >= f->nb_programs) return -1;
    const AVProgram *p = f->programs[program];
    if (key == -2) return p->program_num;
    if (key == -3) return p->nb_stream_indexes;
    if (key < 0 || (unsigned)key >= p->nb_stream_indexes) return -1;
    return p->stream_index[key];
}
uint64_t redux_codec_track_text(uint64_t h, int32_t index, int32_t key) {
    Decode *d = ctx(h);
    if (index < 0 || index >= (int)d->format->nb_streams) return 0;
    AVStream *s = d->format->streams[index];
    if (key == 0) return (uint64_t)(uintptr_t)avcodec_get_name(s->codecpar->codec_id);
    if (key == 3) return (uint64_t)(uintptr_t)s->codecpar->extradata;
    AVDictionaryEntry *entry = av_dict_get(s->metadata, key == 1 ? "language" : "title", NULL, 0);
    return entry ? (uint64_t)(uintptr_t)entry->value : 0;
}
int64_t redux_codec_chapter_info(uint64_t h, int32_t index, int32_t key) {
    Decode *d = ctx(h);
    if (key == 0) return d->format->nb_chapters;
    if (index < 0 || index >= (int)d->format->nb_chapters) return -1;
    AVChapter *c = d->format->chapters[index];
    return av_sat_sub64(av_rescale_q(key == 1 ? c->start : c->end, c->time_base, (AVRational){1,1000}), origin_ms(d));
}
uint64_t redux_codec_chapter_text(uint64_t h, int32_t index) {
    Decode *d = ctx(h);
    if (index < 0 || index >= (int)d->format->nb_chapters) return 0;
    AVDictionaryEntry *entry = av_dict_get(d->format->chapters[index]->metadata, "title", NULL, 0);
    return entry ? (uint64_t)(uintptr_t)entry->value : 0;
}

int32_t redux_codec_flush_audio(uint64_t h) {
    Decode *d = ctx(h);
    if (!d->swr) return initial_audio_append(d,1);
    int samples = swr_get_out_samples(d->swr, 0);
    if (samples <= 0) return samples < 0 ? fail(d, "resampler drain", samples) : initial_audio_append(d,1);
    int r = convert_audio(d, NULL, 0, samples);
    if (r < 0) return -1;
    if (d->trim[0]) {
        r = trim_converted(d, r);
        if (r < 0) return r;
    } else {
        d->timestamp = d->audio_end;
        d->audio_end = redux_decoder_audio_end(d->audio_end, av_rescale(r, 1000, 48000));
    }
    d->output_kind = 2;
    if (d->initial_audio_goal) return initial_audio_append(d,1);
    if (r > 0 && d->compressed_replay_before > 0) {
        if (d->audio_end <= d->compressed_replay_before) { d->output_size=0; return 0; }
        d->compressed_replay_before=0;
    }
    return r > 0 ? 1 : 0;
}



#include "decoder_planes.h"
