#include "filters/switcher/AudioSwitcher/stdafx.h"
#include <memory>
#include "DSUtil/DSUtil.h"
#include "filters/switcher/AudioSwitcher/AudioSwitcher.h"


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
    puts("Verified two same-name WAV sources, legacy labels, and selection in MPC AudioSwitcher");
    return 0;
}

int wmain(int argc, wchar_t** argv) {
    CHECK(argc == 3);
    CHECK(AfxWinInit(GetModuleHandle(nullptr), nullptr, GetCommandLine(), 0));
    OK(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED));
    int result = exercise(argv + 1);
    CoUninitialize();
    return result;
}
