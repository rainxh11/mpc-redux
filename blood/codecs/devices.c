/* DirectShow discovery and file-only FFmpeg recording adapter. */
#include "devices.h"
#define COBJMACROS
#include <windows.h>
#include <dshow.h>
#include <oleauto.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <libavdevice/avdevice.h>
#include <libavformat/avformat.h>
#include <libavcodec/codec_par.h>
#include <libavutil/error.h>
#include <libavutil/mem.h>

typedef struct ReduxDevice { char *name; int kind; } ReduxDevice;
typedef struct ReduxList { ReduxDevice *items; int count; } ReduxList;
static const GUID redux_system_devices = {0x62be5d10,0x60eb,0x11d0,{0xbd,0x3b,0x00,0xa0,0xc9,0x11,0xce,0x86}};
static const GUID redux_create_enum = {0x29840822,0x5b84,0x11d0,{0xbd,0x3b,0x00,0xa0,0xc9,0x11,0xce,0x86}};
static const GUID redux_video_input = {0x860bb310,0x5d01,0x11d0,{0xbd,0x3b,0x00,0xa0,0xc9,0x11,0xce,0x86}};
static const GUID redux_audio_input = {0x33d9a762,0x90c8,0x11d0,{0xbd,0x43,0x00,0xa0,0xc9,0x11,0xce,0x86}};
static const GUID redux_property_bag = {0x55272a00,0x42cb,0x11ce,{0x81,0x35,0x00,0xaa,0x00,0x4b,0xb8,0x51}};
static int redux_devices_category(ICreateDevEnum *system, const GUID *category, int kind, ReduxList *result) {
    IEnumMoniker *enumerator = NULL;
    HRESULT hr = ICreateDevEnum_CreateClassEnumerator(system, category, &enumerator, 0);
    if (hr == S_FALSE) return 1;
    if (FAILED(hr) || !enumerator) return 0;
    IMoniker *moniker = NULL; ULONG fetched = 0;
    while (IEnumMoniker_Next(enumerator, 1, &moniker, &fetched) == S_OK) {
        IPropertyBag *bag = NULL;
        hr = IMoniker_BindToStorage(moniker, NULL, NULL, &redux_property_bag, (void **)&bag);
        if (SUCCEEDED(hr) && bag) {
            VARIANT value; VariantInit(&value);
            if (SUCCEEDED(IPropertyBag_Read(bag, L"FriendlyName", &value, NULL)) && V_VT(&value) == VT_BSTR && V_BSTR(&value)) {
                int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, V_BSTR(&value), -1, NULL, 0, NULL, NULL);
                if (bytes > 1) {
                    char *name = av_malloc((size_t)bytes);
                    if (!name) { VariantClear(&value); IPropertyBag_Release(bag); IMoniker_Release(moniker); IEnumMoniker_Release(enumerator); return 0; }
                    if (!WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, V_BSTR(&value), -1, name, bytes, NULL, NULL)) {av_free(name);}
                    else {
                        ReduxDevice *items = av_realloc_array(result->items, (size_t)result->count + 1, sizeof(*items));
                        if (!items) {av_free(name);VariantClear(&value);IPropertyBag_Release(bag);IMoniker_Release(moniker);IEnumMoniker_Release(enumerator);return 0;}
                        result->items=items;result->items[result->count++]=(ReduxDevice){name,kind};
                    }
                }
            }
            VariantClear(&value); IPropertyBag_Release(bag);
        }
        IMoniker_Release(moniker); moniker=NULL;
    }
    IEnumMoniker_Release(enumerator); return 1;
}
void redux_devices_list_free(void *opaque) {
    ReduxList *list=opaque;if (!list) return;
    for (int i=0;i<list->count;++i) av_free(list->items[i].name);
    av_free(list->items);av_free(list);
}
void *redux_devices_list(void) {
    HRESULT init=CoInitializeEx(NULL, COINIT_MULTITHREADED);
    if (FAILED(init) && init != RPC_E_CHANGED_MODE) return NULL;
    ICreateDevEnum *system=NULL; ReduxList *list=av_mallocz(sizeof(*list));
    HRESULT hr=CoCreateInstance(&redux_system_devices,NULL,CLSCTX_INPROC_SERVER,&redux_create_enum,(void **)&system);
    if (!list || FAILED(hr) || !system || !redux_devices_category(system,&redux_video_input,1,list) || !redux_devices_category(system,&redux_audio_input,2,list)) {
        redux_devices_list_free(list);list=NULL;
    }
    if (system) ICreateDevEnum_Release(system);
    if (SUCCEEDED(init)) CoUninitialize();
    return list;
}
int redux_devices_list_count(const void *opaque) {const ReduxList *list=opaque;return list ? list->count : -1;}
static const ReduxDevice *redux_devices_item(const void *opaque,int i) {const ReduxList *list=opaque;return list && i>=0 && i<list->count ? &list->items[i] : NULL;}
const char *redux_devices_list_name(const void *opaque,int i) {const ReduxDevice *item=redux_devices_item(opaque,i);return item ? item->name : NULL;}
const char *redux_devices_list_description(const void *opaque,int i) {return redux_devices_list_name(opaque,i);}
int redux_devices_list_kind(const void *opaque,int i) {const ReduxDevice *item=redux_devices_item(opaque,i);return item ? item->kind : 0;}
static void redux_devices_error(char *out, size_t len, int code, const char *stage) {
    if (!out || !len) return;
    char detail[AV_ERROR_MAX_STRING_SIZE] = {0};
    av_strerror(code, detail, sizeof(detail));
    snprintf(out, len, "%s: %s", stage, detail);
}
static int redux_devices_interrupted(void *opaque) {
    return atomic_load_explicit((const _Atomic int32_t *)opaque, memory_order_relaxed) != 0;
}

/* This object holds only FFmpeg resources. Blood owns stream selection,
   packet routing, cancellation decisions, and WAV framing. */
typedef struct ReduxCaptureIo {
    const char *source, *destination;
    const int32_t *cancel;
    char *error;
    size_t error_size;
    int device, header;
    AVFormatContext *in, *out;
    AVPacket *packet;
} ReduxCaptureIo;
extern int32_t redux_capture_mux_run(uint64_t handle);
static ReduxCaptureIo *capture_io(uint64_t h) { return (ReduxCaptureIo *)(uintptr_t)h; }
static int capture_fail(ReduxCaptureIo *c, int code, const char *stage) {
    redux_devices_error(c->error, c->error_size, code, stage); return 0;
}
int32_t redux_capture_io_cancelled(uint64_t h) { ReduxCaptureIo *c=capture_io(h); return redux_devices_interrupted((void *)c->cancel); }
int32_t redux_capture_io_open(uint64_t h) {
    ReduxCaptureIo *c=capture_io(h);
    c->in=avformat_alloc_context();
    if (!c->in) return capture_fail(c,AVERROR(ENOMEM),"Allocate input");
    c->in->interrupt_callback.callback=redux_devices_interrupted;
    c->in->interrupt_callback.opaque=(void *)c->cancel;
    const AVInputFormat *input=NULL;
    if (c->device) { avdevice_register_all(); input=av_find_input_format("dshow"); if(!input)return capture_fail(c,AVERROR_DEMUXER_NOT_FOUND,"DirectShow input"); }
    int r=avformat_open_input(&c->in,c->source,input,NULL);
    if(r<0)return capture_fail(c,r,"Open input");
    r=avformat_find_stream_info(c->in,NULL);
    if(r<0)return capture_fail(c,r,"Read stream metadata");
    r=avformat_alloc_output_context2(&c->out,NULL,NULL,c->destination);
    if(r<0 || !c->out)return capture_fail(c,r<0?r:AVERROR(EINVAL),"Select output container");
    c->packet=av_packet_alloc();
    if(!c->packet)return capture_fail(c,AVERROR(ENOMEM),"Allocate packet");
    return 1;
}
int32_t redux_capture_io_stream_count(uint64_t h) {
    ReduxCaptureIo *c=capture_io(h);
    return c->in->nb_streams <= INT32_MAX ? (int32_t)c->in->nb_streams : -1;
}
int32_t redux_capture_io_stream_kind(uint64_t h,int32_t i) {
    ReduxCaptureIo *c=capture_io(h);
    if(i<0 || (unsigned)i>=c->in->nb_streams)return 0;
    switch(c->in->streams[i]->codecpar->codec_type) {
    case AVMEDIA_TYPE_VIDEO:return 1;
    case AVMEDIA_TYPE_AUDIO:return 2;
    case AVMEDIA_TYPE_SUBTITLE:return 3;
    default:return 0;
    }
}
/* Return basic RIFF WAVE properties only for straightforward packed PCM. */
int64_t redux_capture_io_wave_info(uint64_t h,int32_t field) {
    ReduxCaptureIo *c=capture_io(h);
    if (!c->out || strcmp(c->out->oformat->name,"wav") || c->in->nb_streams!=1) return 0;
    AVCodecParameters *p=c->in->streams[0]->codecpar;
    if(p->codec_type!=AVMEDIA_TYPE_AUDIO)return 0;
    int tag=1,bits=0;
    switch(p->codec_id) {
    case AV_CODEC_ID_PCM_U8:bits=8;break;
    case AV_CODEC_ID_PCM_S16LE:bits=16;break;
    case AV_CODEC_ID_PCM_S24LE:bits=24;break;
    case AV_CODEC_ID_PCM_S32LE:bits=32;break;
    default:return 0;
    }
    switch(field){case 0:return tag;case 1:return p->ch_layout.nb_channels;case 2:return p->sample_rate;case 3:return bits;default:return 0;}
}
int32_t redux_capture_io_add_stream(uint64_t h,int32_t i) {
    ReduxCaptureIo *c=capture_io(h);
    if(i<0 || (unsigned)i>=c->in->nb_streams)return -1;
    AVStream *src=c->in->streams[i], *dst=avformat_new_stream(c->out,NULL);
    if(!dst){capture_fail(c,AVERROR(ENOMEM),"Create output stream");return -1;}
    int r=avcodec_parameters_copy(dst->codecpar,src->codecpar);
    if(r<0){capture_fail(c,r,"Copy stream format");return -1;}
    dst->codecpar->codec_tag=0;dst->time_base=src->time_base;
    return (int32_t)dst->index;
}
int32_t redux_capture_io_output_open(uint64_t h,int32_t wave) {
    ReduxCaptureIo *c=capture_io(h);
    if(!(c->out->oformat->flags & AVFMT_NOFILE)) {
        int r=avio_open(&c->out->pb,c->destination,AVIO_FLAG_WRITE);
        if(r<0)return capture_fail(c,r,"Open output");
    }
    if(wave && !c->out->pb)return capture_fail(c,AVERROR(EINVAL),"WAVE output requires file I/O");
    return 1;
}
int32_t redux_capture_io_header(uint64_t h) {
    ReduxCaptureIo *c=capture_io(h);int r=avformat_write_header(c->out,NULL);
    if(r<0)return capture_fail(c,r,"Write output header");c->header=1;return 1;
}
int32_t redux_capture_io_bytes(uint64_t h,const uint8_t *bytes,size_t len) {
    ReduxCaptureIo *c=capture_io(h);
    if(!c->out->pb || len>INT_MAX)return capture_fail(c,AVERROR(EINVAL),"Write WAVE bytes");
    avio_write(c->out->pb,bytes,(int)len);
    if(c->out->pb->error<0)return capture_fail(c,c->out->pb->error,"Write WAVE bytes");
    return 1;
}
int32_t redux_capture_io_read(uint64_t h) {
    ReduxCaptureIo *c=capture_io(h);
    av_packet_unref(c->packet);
    int r=av_read_frame(c->in,c->packet);
    if(r==AVERROR_EOF)return 0;
    if(r<0){capture_fail(c,r,"Read media packet");return -1;}
    return 1;
}
int32_t redux_capture_io_packet_stream(uint64_t h){return capture_io(h)->packet->stream_index;}
int32_t redux_capture_io_packet_size(uint64_t h){return capture_io(h)->packet->size;}
int32_t redux_capture_io_rescale(uint64_t h,int32_t source,int32_t destination) {
    ReduxCaptureIo *c=capture_io(h);
    if(source<0 || (unsigned)source>=c->in->nb_streams || destination<0 || (unsigned)destination>=c->out->nb_streams || c->packet->stream_index!=source)
        return capture_fail(c,AVERROR(EINVAL),"Packet timestamp mapping");
    av_packet_rescale_ts(c->packet,c->in->streams[source]->time_base,c->out->streams[destination]->time_base);
    return 1;
}
int32_t redux_capture_io_write_packet(uint64_t h,int32_t source,int32_t destination,int32_t wave) {
    ReduxCaptureIo *c=capture_io(h);AVPacket *p=c->packet;
    if(source<0 || (unsigned)source>=c->in->nb_streams || destination<0 || (unsigned)destination>=c->out->nb_streams || p->stream_index!=source)
        return capture_fail(c,AVERROR(EINVAL),"Packet stream mapping");
    if(wave) return redux_capture_io_bytes(h,p->data,(size_t)p->size);
    p->stream_index=destination;p->pos=-1;
    int r=av_interleaved_write_frame(c->out,p);
    if(r<0)return capture_fail(c,r,"Write media packet");return 1;
}
int32_t redux_capture_io_finish(uint64_t h,int32_t wave,const uint8_t *header,size_t len,int32_t pad) {
    ReduxCaptureIo *c=capture_io(h);
    if(wave) {
        if(pad){uint8_t zero=0;if(!redux_capture_io_bytes(h,&zero,1))return 0;}
        if(avio_seek(c->out->pb,0,SEEK_SET)<0)return capture_fail(c,AVERROR(EIO),"Seek WAVE header");
        if(!redux_capture_io_bytes(h,header,len))return 0;
        avio_flush(c->out->pb);
        if(c->out->pb->error<0)return capture_fail(c,c->out->pb->error,"Flush WAVE file");
    } else {
        int r=av_write_trailer(c->out);c->header=0;
        if(r<0)return capture_fail(c,r,"Write output trailer");
    }
    return 1;
}
void redux_capture_io_error(uint64_t h,int32_t which) {
    ReduxCaptureIo *c=capture_io(h);
    switch(which){
    case 1:capture_fail(c,AVERROR_STREAM_NOT_FOUND,"Find media streams");break;
    case 2:capture_fail(c,AVERROR_INVALIDDATA,"No media packets");break;
    case 3:capture_fail(c,AVERROR_INVALIDDATA,"Invalid or oversized WAVE packet");break;
    default:capture_fail(c,AVERROR(EINVAL),"Invalid capture state");break;
    }
}
static int redux_devices_record(const char *source,const char *destination,const int32_t *cancel,char *error,size_t error_size,int device) {
    if(!source || !destination || !cancel)return 0;
    if(error && error_size)error[0]=0;
    ReduxCaptureIo c={0};c.source=source;c.destination=destination;c.cancel=cancel;c.error=error;c.error_size=error_size;c.device=device;
    int result=redux_capture_mux_run((uint64_t)(uintptr_t)&c);
    if(c.header && c.out)av_write_trailer(c.out);
    av_packet_free(&c.packet);
    if(c.out && !(c.out->oformat->flags & AVFMT_NOFILE))avio_closep(&c.out->pb);
    avformat_free_context(c.out);avformat_close_input(&c.in);
    return result;
}
int redux_devices_remux(const char *source,const char *destination,const int32_t *cancel,char *error,size_t error_size) {return redux_devices_record(source,destination,cancel,error,error_size,0);}
int redux_devices_capture(const char *source,const char *destination,const int32_t *cancel,char *error,size_t error_size) {return redux_devices_record(source,destination,cancel,error,error_size,1);}
