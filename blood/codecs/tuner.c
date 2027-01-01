#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <dshow.h>
#include <bdaiface.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* Private GUIDs avoid adding SDK GUID objects to the application ABI. */
static const GUID graph_clsid={0xe436ebb3,0x524f,0x11ce,{0x9f,0x53,0,0x20,0xaf,0x0b,0xa7,0x70}};
static const GUID graph_iid={0x56a868a9,0x0ad4,0x11ce,{0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70}};
static const GUID control_iid={0x56a868b1,0x0ad4,0x11ce,{0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70}};
static const GUID filter_iid={0x56a86895,0x0ad4,0x11ce,{0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70}};
static const GUID sys_clsid={0x62be5d10,0x60eb,0x11d0,{0xbd,0x3b,0,0xa0,0xc9,0x11,0xce,0x86}};
static const GUID sys_iid={0x29840822,0x5b84,0x11d0,{0xbd,0x3b,0,0xa0,0xc9,0x11,0xce,0x86}};
static const GUID tuner_category={0x71985f48,0x1ca1,0x11d3,{0x9c,0xc8,0,0xc0,0x4f,0x79,0x71,0xe0}};
static const GUID receiver_category={0xfd0a5af4,0xb41d,0x11d2,{0x9c,0x95,0,0xc0,0x4f,0x79,0x71,0xe0}};
static const GUID dvbt_clsid={0x216c62df,0x6d7f,0x4e9a,{0x85,0x71,0x05,0xf1,0x4e,0xdb,0x76,0x6a}};
static const GUID grabber_clsid={0xc1f400a0,0x3f08,0x11d3,{0x9f,0x0b,0,0x60,0x08,0x03,0x9e,0x37}};
static const GUID grabber_iid={0x6b652fff,0x11fe,0x4fce,{0x92,0xad,0x02,0x66,0xb5,0xd7,0xc7,0x8f}};
static const GUID callback_iid={0x0579154a,0x2b53,0x4994,{0xb0,0xd0,0xe7,0x73,0x14,0x8e,0xff,0x85}};
static const GUID unknown_iid={0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const GUID null_clsid={0xc1f400a4,0x3f08,0x11d3,{0x9f,0x0b,0,0x60,0x08,0x03,0x9e,0x37}};
static const GUID topology_iid={0x79b56888,0x7fea,0x4690,{0xb4,0x5d,0x38,0xfd,0x3c,0x78,0x49,0xbe}};
static const GUID frequency_iid={0x71985f47,0x1ca1,0x11d3,{0x9c,0xc8,0,0xc0,0x4f,0x79,0x71,0xe0}};
static const GUID device_control_iid={0xfd0a5af3,0xb41d,0x11d2,{0x9c,0x95,0,0xc0,0x4f,0x79,0x71,0xe0}};
static const GUID stream_type={0xe436eb83,0x524f,0x11ce,{0x9f,0x53,0,0x20,0xaf,0x0b,0xa7,0x70}};
static const GUID ts_subtype={0xe06d8023,0xdb46,0x11cf,{0xb4,0xd1,0,0x80,0x5f,0x6c,0xbb,0xea}};

typedef struct SampleGrabber SampleGrabber;
typedef struct SampleCallback SampleCallback;
typedef void (*SampleFn)(void*,const uint8_t*,size_t);
typedef struct GrabberVtable {
 HRESULT (STDMETHODCALLTYPE *QueryInterface)(SampleGrabber*,REFIID,void**);
 ULONG (STDMETHODCALLTYPE *AddRef)(SampleGrabber*); ULONG (STDMETHODCALLTYPE *Release)(SampleGrabber*);
 HRESULT (STDMETHODCALLTYPE *SetOneShot)(SampleGrabber*,BOOL);
 HRESULT (STDMETHODCALLTYPE *SetMediaType)(SampleGrabber*,const AM_MEDIA_TYPE*);
 HRESULT (STDMETHODCALLTYPE *GetConnectedMediaType)(SampleGrabber*,AM_MEDIA_TYPE*);
 HRESULT (STDMETHODCALLTYPE *SetBufferSamples)(SampleGrabber*,BOOL);
 HRESULT (STDMETHODCALLTYPE *GetCurrentBuffer)(SampleGrabber*,long*,long*);
 HRESULT (STDMETHODCALLTYPE *GetCurrentSample)(SampleGrabber*,IMediaSample**);
 HRESULT (STDMETHODCALLTYPE *SetCallback)(SampleGrabber*,SampleCallback*,long);
} GrabberVtable;
struct SampleGrabber { const GrabberVtable *lpVtbl; };
typedef struct CallbackVtable {
 HRESULT (STDMETHODCALLTYPE *QueryInterface)(SampleCallback*,REFIID,void**);
 ULONG (STDMETHODCALLTYPE *AddRef)(SampleCallback*); ULONG (STDMETHODCALLTYPE *Release)(SampleCallback*);
 HRESULT (STDMETHODCALLTYPE *SampleCB)(SampleCallback*,double,IMediaSample*);
 HRESULT (STDMETHODCALLTYPE *BufferCB)(SampleCallback*,double,BYTE*,long);
} CallbackVtable;
struct SampleCallback { const CallbackVtable *lpVtbl; volatile LONG refs; SampleFn fn; void *context; };
static HRESULT STDMETHODCALLTYPE cb_query(SampleCallback *s,REFIID id,void **out) {
 if(!out) return E_POINTER; *out=NULL;
 if(IsEqualGUID(id,&unknown_iid)||IsEqualGUID(id,&callback_iid)){*out=s;InterlockedIncrement(&s->refs);return S_OK;}return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE cb_add(SampleCallback *s){return (ULONG)InterlockedIncrement(&s->refs);}
static ULONG STDMETHODCALLTYPE cb_release(SampleCallback *s){LONG n=InterlockedDecrement(&s->refs);if(!n)free(s);return (ULONG)n;}
static HRESULT STDMETHODCALLTYPE cb_sample(SampleCallback *s,double t,IMediaSample *v){(void)s;(void)t;(void)v;return E_NOTIMPL;}
static HRESULT STDMETHODCALLTYPE cb_buffer(SampleCallback *s,double t,BYTE *data,long n){(void)t;if(data&&n>0)s->fn(s->context,data,(size_t)n);return S_OK;}
static const CallbackVtable callback_vtable={cb_query,cb_add,cb_release,cb_sample,cb_buffer};
/* Exercise exactly the callback used by the live graph without starting COM. */
int32_t redux_tuner_callback_test(SampleFn fn,void *context,const uint8_t *data,size_t len){
 if(!fn||(!data&&len)||len>LONG_MAX)return 0;SampleCallback cb={&callback_vtable,1,fn,context};return SUCCEEDED(cb_buffer(&cb,0,(BYTE*)data,(long)len));
}

typedef struct Graph {
 IGraphBuilder *graph; IMediaControl *media; IBaseFilter *provider,*tuner,*receiver,*grabfilter,*nullfilter;
 SampleGrabber *grabber; SampleCallback *callback; IBDA_DeviceControl *device; IBDA_FrequencyFilter *frequency;
 int apartment; int running;
} Graph;
static void release_unknown(void *obj){if(obj)IUnknown_Release((IUnknown*)obj);}
static int graph_free(Graph *g){
 if(!g)return 1;
 if(g->running && g->media) {
  OAFilterState state=State_Running;
  HRESULT hr=IMediaControl_Stop(g->media);
  if(FAILED(hr) || IMediaControl_GetState(g->media,3000,&state)!=S_OK || state!=State_Stopped) return 0;
  g->running=0;
 }
 if(g->grabber && FAILED(g->grabber->lpVtbl->SetCallback(g->grabber,NULL,1)))return 0;
 release_unknown(g->frequency);release_unknown(g->device);release_unknown(g->grabber);release_unknown(g->media);
 release_unknown(g->nullfilter);release_unknown(g->grabfilter);release_unknown(g->receiver);release_unknown(g->tuner);release_unknown(g->provider);release_unknown(g->graph);
 if(g->callback)cb_release(g->callback);if(g->apartment)CoUninitialize();free(g);return 1;
}
int32_t redux_tuner_graph_close(void *opaque){return graph_free((Graph*)opaque);}
/* Select exactly one endpoint so a user does not accidentally activate another tuner. */
static HRESULT unique_filter(REFGUID category,IBaseFilter **out){
 ICreateDevEnum *sys=NULL;IEnumMoniker *en=NULL;IMoniker *item=NULL,*next=NULL;ULONG got=0;HRESULT hr;
 *out=NULL;hr=CoCreateInstance(&sys_clsid,NULL,CLSCTX_INPROC_SERVER,&sys_iid,(void**)&sys);if(FAILED(hr))return hr;
 hr=ICreateDevEnum_CreateClassEnumerator(sys,category,&en,0);if(hr!=S_OK||!en){hr=HRESULT_FROM_WIN32(ERROR_NOT_FOUND);goto done;}
 hr=IEnumMoniker_Next(en,1,&item,&got);if(hr!=S_OK||!item){hr=HRESULT_FROM_WIN32(ERROR_NOT_FOUND);goto done;}
 got=0;hr=IEnumMoniker_Next(en,1,&next,&got);if(hr==S_OK&&next){hr=HRESULT_FROM_WIN32(ERROR_DUP_NAME);goto done;}
 if(hr!=S_FALSE){if(SUCCEEDED(hr))hr=E_FAIL;goto done;}
 hr=IMoniker_BindToObject(item,NULL,NULL,&filter_iid,(void**)out);
 done:release_unknown(next);release_unknown(item);release_unknown(en);release_unknown(sys);return hr;
}
static HRESULT connect_filters(IGraphBuilder *graph,IBaseFilter *left,IBaseFilter *right){
 IEnumPins *outs=NULL,*ins=NULL;IPin *op=NULL,*ip=NULL;ULONG n=0;PIN_DIRECTION d;HRESULT result=VFW_E_CANNOT_CONNECT;
 if(FAILED(IBaseFilter_EnumPins(left,&outs)))return result;
 while(IEnumPins_Next(outs,1,&op,&n)==S_OK){
  if(SUCCEEDED(IPin_QueryDirection(op,&d))&&d==PINDIR_OUTPUT&&SUCCEEDED(IBaseFilter_EnumPins(right,&ins))){
   while(IEnumPins_Next(ins,1,&ip,&n)==S_OK){if(SUCCEEDED(IPin_QueryDirection(ip,&d))&&d==PINDIR_INPUT)result=IGraphBuilder_ConnectDirect(graph,op,ip,NULL);IPin_Release(ip);ip=NULL;if(SUCCEEDED(result))break;}
   IEnumPins_Release(ins);ins=NULL;
  }
  IPin_Release(op);op=NULL;if(SUCCEEDED(result))break;
 }
 IEnumPins_Release(outs);return result;
}
static HRESULT frequency_control(IBaseFilter *filter,IBDA_FrequencyFilter **out){
 IBDA_Topology *top=NULL;IUnknown *node=NULL;ULONG count=0,types[32],n=0;GUID ids[32];HRESULT hr;
 *out=NULL;hr=IBaseFilter_QueryInterface(filter,&topology_iid,(void**)&top);if(FAILED(hr))return hr;
 hr=IBDA_Topology_GetNodeTypes(top,&count,32,types);if(FAILED(hr))goto done;if(count>32){hr=E_FAIL;goto done;}
 hr=E_NOINTERFACE;
 for(ULONG i=0;i<count;i++){
  n=0;if(FAILED(IBDA_Topology_GetNodeInterfaces(top,types[i],&n,32,ids))||n>32)continue;
  for(ULONG j=0;j<n;j++)if(IsEqualGUID(&ids[j],&frequency_iid)){
   hr=IBDA_Topology_GetControlNode(top,0,1,types[i],&node);
   if(SUCCEEDED(hr)&&node)hr=IUnknown_QueryInterface(node,&frequency_iid,(void**)out);
   else if(SUCCEEDED(hr))hr=E_FAIL;
   release_unknown(node);node=NULL;if(SUCCEEDED(hr))goto done;
  }
 }
 done:IBDA_Topology_Release(top);return hr;
}
/* The caller invokes this only for an explicit tuner operation, on its own COM thread. */
void *redux_tuner_graph_open(SampleFn fn,void *context,int32_t *error){
 Graph *g=NULL;HRESULT hr;AM_MEDIA_TYPE type;IBaseFilter *end=NULL;
 if(error)*error=E_INVALIDARG;if(!fn)return NULL;
 g=calloc(1,sizeof(*g));if(!g){if(error)*error=E_OUTOFMEMORY;return NULL;}
 hr=CoInitializeEx(NULL,COINIT_MULTITHREADED);if(FAILED(hr))goto fail;g->apartment=1;
 hr=CoCreateInstance(&graph_clsid,NULL,CLSCTX_INPROC_SERVER,&graph_iid,(void**)&g->graph);if(FAILED(hr))goto fail;
 hr=CoCreateInstance(&dvbt_clsid,NULL,CLSCTX_INPROC_SERVER,&filter_iid,(void**)&g->provider);if(FAILED(hr))goto fail;
 hr=unique_filter(&tuner_category,&g->tuner);if(FAILED(hr))goto fail;
 hr=IGraphBuilder_AddFilter(g->graph,g->provider,L"DVB-T provider");if(FAILED(hr))goto fail;
 hr=IGraphBuilder_AddFilter(g->graph,g->tuner,L"BDA tuner");if(FAILED(hr))goto fail;
 hr=connect_filters(g->graph,g->provider,g->tuner);if(FAILED(hr))goto fail;
 hr=IBaseFilter_QueryInterface(g->tuner,&device_control_iid,(void**)&g->device);if(FAILED(hr))goto fail;
 hr=frequency_control(g->tuner,&g->frequency);if(FAILED(hr))goto fail;
 hr=CoCreateInstance(&grabber_clsid,NULL,CLSCTX_INPROC_SERVER,&filter_iid,(void**)&g->grabfilter);if(FAILED(hr))goto fail;
 hr=IBaseFilter_QueryInterface(g->grabfilter,&grabber_iid,(void**)&g->grabber);if(FAILED(hr))goto fail;
 memset(&type,0,sizeof(type));type.majortype=stream_type;type.subtype=ts_subtype;
 hr=g->grabber->lpVtbl->SetMediaType(g->grabber,&type);if(FAILED(hr))goto fail;
 hr=IGraphBuilder_AddFilter(g->graph,g->grabfilter,L"TS sample sink");if(FAILED(hr))goto fail;
 end=g->tuner;hr=connect_filters(g->graph,end,g->grabfilter);
 if(FAILED(hr)){
  hr=unique_filter(&receiver_category,&g->receiver);if(FAILED(hr))goto fail;
  hr=IGraphBuilder_AddFilter(g->graph,g->receiver,L"BDA receiver");if(FAILED(hr))goto fail;
  hr=connect_filters(g->graph,g->tuner,g->receiver);if(FAILED(hr))goto fail;
  end=g->receiver;hr=connect_filters(g->graph,end,g->grabfilter);if(FAILED(hr))goto fail;
 }
 hr=CoCreateInstance(&null_clsid,NULL,CLSCTX_INPROC_SERVER,&filter_iid,(void**)&g->nullfilter);if(FAILED(hr))goto fail;
 hr=IGraphBuilder_AddFilter(g->graph,g->nullfilter,L"TS renderer");if(FAILED(hr))goto fail;
 hr=connect_filters(g->graph,g->grabfilter,g->nullfilter);if(FAILED(hr))goto fail;
 g->callback=calloc(1,sizeof(*g->callback));if(!g->callback){hr=E_OUTOFMEMORY;goto fail;}
 *g->callback=(SampleCallback){&callback_vtable,1,fn,context};
 hr=g->grabber->lpVtbl->SetBufferSamples(g->grabber,FALSE);if(FAILED(hr))goto fail;
 hr=g->grabber->lpVtbl->SetCallback(g->grabber,g->callback,1);if(FAILED(hr))goto fail;
 hr=IGraphBuilder_QueryInterface(g->graph,&control_iid,(void**)&g->media);if(FAILED(hr))goto fail;
 if(error)*error=0;return g;
 fail:if(error)*error=hr;graph_free(g);return NULL;
}
int32_t redux_tuner_graph_tune(void *opaque,uint32_t frequency_khz,uint32_t bandwidth_mhz){
 Graph *g=opaque;HRESULT hr;if(!g||!frequency_khz||!bandwidth_mhz)return E_INVALIDARG;
 hr=IBDA_DeviceControl_StartChanges(g->device);if(FAILED(hr))return hr;
 hr=IBDA_FrequencyFilter_put_Bandwidth(g->frequency,bandwidth_mhz);if(FAILED(hr))return hr;
 hr=IBDA_FrequencyFilter_put_Frequency(g->frequency,frequency_khz);if(FAILED(hr))return hr;
 hr=IBDA_DeviceControl_CheckChanges(g->device);if(FAILED(hr))return hr;
 return IBDA_DeviceControl_CommitChanges(g->device);
}
int32_t redux_tuner_graph_run(void *opaque){
 Graph *g=opaque;OAFilterState state=State_Stopped;HRESULT hr;if(!g)return E_INVALIDARG;
 hr=IMediaControl_Run(g->media);if(FAILED(hr))return hr;g->running=1;
 hr=IMediaControl_GetState(g->media,3000,&state);if(hr!=S_OK||state!=State_Running)return E_FAIL;return S_OK;
}
int32_t redux_tuner_graph_stop(void *opaque){
 Graph *g=opaque;OAFilterState state=State_Running;HRESULT hr;if(!g)return E_INVALIDARG;
 hr=IMediaControl_Stop(g->media);if(FAILED(hr))return hr;
 hr=IMediaControl_GetState(g->media,3000,&state);if(hr!=S_OK||state!=State_Stopped)return E_FAIL;
 g->running=0;return S_OK;
}
