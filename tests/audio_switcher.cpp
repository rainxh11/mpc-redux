#include "filters/switcher/AudioSwitcher/stdafx.h"
#include <memory>
#include "DSUtil/DSUtil.h"
#include "filters/switcher/AudioSwitcher/AudioSwitcher.h"
#include "filters/parser/MatroskaSplitter/MatroskaSplitter.h"
#include "activate_audio.inc"
#include "DSUtil/Profile.h"

// The internal Matroska source reads the same application profile as MPC-BE.
static CModApp app;


#define REGISTER_FILTER
#include "filters/ffmpeg_link_fix.h"
#undef REGISTER_FILTER
extern "C" { int mingw_app_type = 1; }

#define CHECK(expr) do { if (!(expr)) { fprintf(stderr, "line %d: %s\n", __LINE__, #expr); return 1; } } while (0)
#define OK(expr) do { const HRESULT result = (expr); if (FAILED(result)) { fprintf(stderr, "line %d: %s failed (0x%08lx)\n", __LINE__, #expr, result); return 1; } } while (0)

// Exercise the production filter without starting playback or touching an audio device.
static int exercise(wchar_t** paths) {
    CComPtr<IGraphBuilder> graph;
    OK(graph.CoCreateInstance(CLSID_FilterGraph));
    HRESULT hr = S_OK;
    CComPtr<IBaseFilter> filter = static_cast<IBaseFilter*>(new CAudioSwitcherFilter(nullptr, &hr));
    OK(hr);
    OK(graph->AddFilter(filter, L"Switcher"));
    CComQIPtr<IAMStreamSelect> legacy = filter.p;
    CComQIPtr<ICanopyAudioTracks> tracks = filter.p;
    CHECK(legacy && tracks);
    const CLSID waveParser = {0xd51bd5a1,0x7548,0x11cf,{0xa5,0x20,0,0x80,0xc7,0x7e,0xf5,0x8a}};
    for (int i = 0; i < 2; ++i) {
        CComPtr<IBaseFilter> source, parser;
        OK(source.CoCreateInstance(CLSID_AsyncReader));
        OK(parser.CoCreateInstance(waveParser));
        CComQIPtr<IFileSourceFilter> file = source.p;
        CHECK(file);
        OK(file->Load(paths[i], nullptr));
        OK(graph->AddFilter(source, i ? L"Source B" : L"Source A"));
        OK(graph->AddFilter(parser, i ? L"Parser B" : L"Parser A"));
        OK(graph->ConnectDirect(GetFirstPin(source, PINDIR_OUTPUT), GetFirstPin(parser), nullptr));
        IPin* pin = GetFirstDisconnectedPin(filter, PINDIR_INPUT);
        CHECK(pin);
        OK(graph->ConnectDirect(GetFirstPin(parser, PINDIR_OUTPUT), pin, nullptr));
    }
    DWORD count = 0;
    OK(legacy->Count(&count));
    CHECK(count == 2);
    for (long selected : {1, 0}) {
        OK(legacy->Enable(selected, AMSTREAMSELECTENABLE_ENABLE));
        for (long i = 0; i < 2; ++i) {
            DWORD flags = 0, original = 0;
            CComHeapPtr<WCHAR> source, name, label;
            OK(tracks->InfoWithSource(i, nullptr, &flags, nullptr, nullptr, &name, nullptr, nullptr, &source));
            OK(legacy->Info(i, nullptr, &original, nullptr, nullptr, &label, nullptr, nullptr));
            CHECK(source && !wcscmp(source, paths[i]));
            CHECK(name && label && !wcscmp(name, label));
            CHECK(flags == original && (flags != 0) == (i == selected));
        }
    }
    CHECK(activate_audio(legacy, paths[1], 1));
    CHECK(activate_audio(legacy, paths[0], 2));
    CHECK(!activate_audio(legacy, L"absent.wav", 1));
    puts("Verified two same-name WAV sources, legacy labels, and selection in MPC AudioSwitcher");

    CComPtr<IBaseFilter> matroska = static_cast<IBaseFilter*>(new CMatroskaSourceFilter(nullptr, &hr));
    OK(hr);
    OK(graph->AddFilter(matroska, L"Matroska"));
    CComQIPtr<IFileSourceFilter> file = matroska.p;
    CHECK(file);
    OK(file->Load(paths[2], nullptr));
    for (int i = 0; i < 2; ++i) {
        IPin* output = GetFirstDisconnectedPin(matroska, PINDIR_OUTPUT);
        IPin* input = GetFirstDisconnectedPin(filter, PINDIR_INPUT);
        CHECK(output && input);
        OK(graph->ConnectDirect(output, input, nullptr));
    }
    OK(legacy->Count(&count));
    CHECK(count == 4);
    CHECK(activate_audio(legacy, paths[2], 2));
    for (long i = 0; i < 4; ++i) {
        DWORD flags = 0;
        CComHeapPtr<WCHAR> origin;
        OK(tracks->InfoWithSource(i, nullptr, &flags, nullptr, nullptr, nullptr, nullptr, nullptr, &origin));
        CHECK(origin && !wcscmp(origin, paths[i < 2 ? i : 2]));
        CHECK((flags != 0) == (i == 3));
    }
    puts("Verified last track activation for a two-stream file through MPC Matroska Source");
    return 0;
}

// An inert splitter with a video stream followed by two audio streams. The
// running graph has no renderer and the output pin never delivers samples.
class TestSplitter : public CBaseFilter, public IAMStreamSelect {
    class Output final : public CBaseOutputPin {
    public:
        Output(CBaseFilter* owner, CCritSec* lock, HRESULT* hr)
            : CBaseOutputPin(L"Audio", owner, lock, hr, L"Audio") {}
        HRESULT CheckMediaType(const CMediaType* type) override {
            return type->majortype == MEDIATYPE_Audio ? S_OK : VFW_E_TYPE_NOT_ACCEPTED;
        }
        HRESULT GetMediaType(int i, CMediaType* type) override {
            if (i != 0) return VFW_S_NO_MORE_ITEMS;
            WAVEFORMATEX pcm = {WAVE_FORMAT_PCM, 2, 48000, 192000, 4, 16, 0};
            type->SetType(&MEDIATYPE_Audio);
            type->SetSubtype(&MEDIASUBTYPE_PCM);
            type->SetFormatType(&FORMAT_WaveFormatEx);
            type->SetSampleSize(4);
            return type->SetFormat(reinterpret_cast<BYTE*>(&pcm), sizeof(pcm)) ? S_OK : E_OUTOFMEMORY;
        }
        HRESULT DecideBufferSize(IMemAllocator* allocator, ALLOCATOR_PROPERTIES*) override {
            ALLOCATOR_PROPERTIES request = {1, 4096, 1, 0}, actual{};
            return allocator->SetProperties(&request, &actual);
        }
    };
    CCritSec lock;
    Output output;
    long active = 1;
public:
    long requested = -1;
    HRESULT response = S_OK;
    explicit TestSplitter(HRESULT* hr) : CBaseFilter(L"Splitter", nullptr, &lock, CLSID_NULL),
        output(this, &lock, hr) {}
    DECLARE_IUNKNOWN
    STDMETHODIMP NonDelegatingQueryInterface(REFIID id, void** object) override {
        if (id == IID_IAMStreamSelect) return GetInterface(static_cast<IAMStreamSelect*>(this), object);
        return CBaseFilter::NonDelegatingQueryInterface(id, object);
    }
    int GetPinCount() override { return 1; }
    CBasePin* GetPin(int i) override { return i == 0 ? &output : nullptr; }
    STDMETHODIMP Count(DWORD* count) override { *count = 3; return S_OK; }
    STDMETHODIMP Info(long i, AM_MEDIA_TYPE** type, DWORD* flags, LCID*, DWORD*, WCHAR** name,
                      IUnknown**, IUnknown**) override {
        if (i < 0 || i >= 3) return E_INVALIDARG;
        if (type) {
            CMediaType mt;
            mt.SetType(i == 0 ? &MEDIATYPE_Video : &MEDIATYPE_Audio);
            *type = CreateMediaType(&mt);
            if (!*type) return E_OUTOFMEMORY;
        }
        if (flags) *flags = i == active ? AMSTREAMSELECTINFO_ENABLED : 0;
        return name ? SHStrDupW(i == 0 ? L"Video" : L"Audio", name) : S_OK;
    }
    STDMETHODIMP Enable(long i, DWORD flags) override {
        if (i < 1 || i >= 3 || flags != AMSTREAMSELECTENABLE_ENABLE) return E_INVALIDARG;
        requested = i;
        if (SUCCEEDED(response)) active = i;
        return response;
    }
};

static int exerciseNestedSelection() {
    CComPtr<IGraphBuilder> graph;
    OK(graph.CoCreateInstance(CLSID_FilterGraph));
    HRESULT hr = S_OK;
    CComPtr<IBaseFilter> filter = static_cast<IBaseFilter*>(new CAudioSwitcherFilter(nullptr, &hr));
    OK(hr);
    OK(graph->AddFilter(filter, L"Switcher"));
    CComQIPtr<IAMStreamSelect> tracks = filter.p;
    CComQIPtr<IMediaControl> control = graph.p;
    CHECK(tracks && control);
    CComPtr<TestSplitter> first = new TestSplitter(&hr);
    OK(hr);
    CComPtr<TestSplitter> second = new TestSplitter(&hr);
    OK(hr);
    for (auto source : {first.p, second.p}) {
        OK(graph->AddFilter(source, source == first.p ? L"A" : L"B"));
        OK(graph->ConnectDirect(source->GetPin(0), GetFirstDisconnectedPin(filter, PINDIR_INPUT), nullptr));
    }
    DWORD count = 0;
    OK(tracks->Count(&count));
    CHECK(count == 4);
    OK(control->Run());
    auto running = [&] {
        OAFilterState state = -1;
        return control->GetState(1000, &state) == S_OK && state == State_Running;
    };
    CHECK(running());
    second->response = E_ACCESSDENIED;
    const auto failed = tracks->Enable(3, AMSTREAMSELECTENABLE_ENABLE);
    DWORD original = 0, other = 0;
    OK(tracks->Info(0, nullptr, &original, nullptr, nullptr, nullptr, nullptr, nullptr));
    OK(tracks->Info(2, nullptr, &other, nullptr, nullptr, nullptr, nullptr, nullptr));
    const bool resumed = running();
    const auto invalid = tracks->Enable(4, AMSTREAMSELECTENABLE_ENABLE);
    const bool resumedInvalid = running();
    OK(control->Stop());
    printf("Nested selection HRESULT 0x%08lx, original %lu, other %lu, running after failure %d, after invalid %d\n",
           failed, original, other, resumed, resumedInvalid);
    CHECK(second->requested == 2 && failed == E_ACCESSDENIED);
    CHECK(original && !other && resumed);
    CHECK(invalid == E_INVALIDARG && resumedInvalid);
    second->response = S_OK;
    OK(tracks->Enable(3, AMSTREAMSELECTENABLE_ENABLE));
    OK(tracks->Info(3, nullptr, &other, nullptr, nullptr, nullptr, nullptr, nullptr));
    CHECK(other);
    // A failure on the already active splitter must keep its selected track.
    second->response = E_ABORT;
    CHECK(tracks->Enable(2, AMSTREAMSELECTENABLE_ENABLE) == E_ABORT && second->requested == 1);
    OK(tracks->Info(3, nullptr, &other, nullptr, nullptr, nullptr, nullptr, nullptr));
    CHECK(other);
    puts("Verified nested splitter failures, input rollback, graph resume and retry");
    return 0;
}

int wmain(int argc, wchar_t** argv) {
    CHECK(argc == 4);
    CHECK(AfxWinInit(GetModuleHandle(nullptr), nullptr, GetCommandLine(), 0));
    OK(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED));
    int result = exercise(argv + 1);
    if (!result) result = exerciseNestedSelection();
    CoUninitialize();
    return result;
}
