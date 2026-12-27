#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "active_filters.h"
#include "filters/parser/AviSplitter/AviSplitter.h"
#include "filters/parser/MpegSplitter/MpegSplitter.h"
#include "filters/parser/MatroskaSplitter/MatroskaSplitter.h"
#include "filters/reader/CDDAReader/CDDAReader.h"
#include "filters/reader/VTSReader/VTSReader.h"
#include "filters/transform/MpaDecFilter/MpaDecFilter.h"
#include "filters/transform/DVDVideoDecoder/MpcDvdVideoDecoder.h"
#include "filters/transform/MPCVideoDec/MPCVideoDec.h"
#include "filters/renderer/MpcAudioRenderer/MpcAudioRenderer.h"
#include "DSUtil/MediaTypeEx.h"
#include <memory>

const CAppSettings& canopy_defaults();
void catalog_readers(Catalog&);
void catalog_decoders(Catalog&);
void catalog_videodec(Catalog&);
void catalog_av(Catalog&);

struct ActiveFilters {
    static IGraphBuilder2* graph(CMainFrame* frame) { return frame ? frame->m_pGB.p : nullptr; }
};

namespace {
struct Item { CComPtr<IBaseFilter> filter; CString name, clsid, family, prefix; bool owned, properties; };
std::vector<Item> items;
CComPtr<IGraphBuilder2> graph;
std::unique_ptr<Catalog> selected;
int selectedIndex=-1;
CString error;

CString guid(REFGUID id) { wchar_t text[40]{}; StringFromGUID2(id,text,40); return text; }
CString mediaDescription(const AM_MEDIA_TYPE& mt) {
    CString text=GetGUIDString(mt.majortype)+L" / "+GetGUIDString(mt.subtype);
    CString extra;
    if (mt.pbFormat && mt.formattype==FORMAT_WaveFormatEx && mt.cbFormat>=sizeof(WAVEFORMATEX)) {
        auto wave=reinterpret_cast<const WAVEFORMATEX*>(mt.pbFormat);
        extra.Format(L"\n%u channels, %u Hz, %u-bit, format 0x%04X",wave->nChannels,wave->nSamplesPerSec,wave->wBitsPerSample,wave->wFormatTag);
    } else if (mt.pbFormat && mt.formattype==FORMAT_VideoInfo && mt.cbFormat>=sizeof(VIDEOINFOHEADER)) {
        auto video=reinterpret_cast<const VIDEOINFOHEADER*>(mt.pbFormat);
        extra.Format(L"\n%ld × %ld, %u-bit",video->bmiHeader.biWidth,video->bmiHeader.biHeight,video->bmiHeader.biBitCount);
        if (video->AvgTimePerFrame>0) { CString rate; rate.Format(L", %.3f fps",10000000.0/double(video->AvgTimePerFrame)); extra+=rate; }
    } else if (mt.pbFormat && mt.formattype==FORMAT_VideoInfo2 && mt.cbFormat>=sizeof(VIDEOINFOHEADER2)) {
        auto video=reinterpret_cast<const VIDEOINFOHEADER2*>(mt.pbFormat);
        extra.Format(L"\n%ld × %ld, %u-bit",video->bmiHeader.biWidth,video->bmiHeader.biHeight,video->bmiHeader.biBitCount);
        if (video->AvgTimePerFrame>0) { CString rate; rate.Format(L", %.3f fps",10000000.0/double(video->AvgTimePerFrame)); extra+=rate; }
    }
    return text+extra+L"\nFormat: "+guid(mt.formattype);
}
bool valid() {
    auto frame=AfxGetMainFrame();
    if (!graph || ActiveFilters::graph(frame) != graph.p) { error=L"Playback changed. Refresh the filter list."; return false; }
    return true;
}
Item* item(int i) {
    if (!valid()) return nullptr;
    if (i<0 || size_t(i)>=items.size()) { error=L"This filter is no longer available."; return nullptr; }
    FILTER_INFO info{};
    if (FAILED(items[i].filter->QueryFilterInfo(&info))) { error=L"This filter is no longer available."; return nullptr; }
    bool inGraph=info.pGraph==graph.p;
    if (info.pGraph) info.pGraph->Release();
    if (!inGraph) { error=L"The graph changed. Refresh the filter list."; return nullptr; }
    return &items[i];
}
void classify(Item& x) {
    if (CComQIPtr<IMpaDecFilter>(x.filter)) { x.family=L"Audio decoder"; x.prefix=L"decoder.audio."; }
    else if (CComQIPtr<IMpcDvdVideoDec>(x.filter)) { x.family=L"MPEG-2 video decoder"; x.prefix=L"decoder.video."; }
    else if (CComQIPtr<IMPCVideoDecFilter>(x.filter)) { x.family=L"Video decoder"; x.prefix=L"videodec."; }
    else if (CComQIPtr<IAviSplitterFilter>(x.filter)) { x.family=L"AVI splitter"; x.prefix=L"readers.avi."; }
    else if (CComQIPtr<IMpegSplitterFilter>(x.filter)) { x.family=L"MPEG splitter"; x.prefix=L"readers.mpeg."; }
    else if (CComQIPtr<IMatroskaSplitterFilter>(x.filter)) { x.family=L"Matroska splitter"; x.prefix=L"readers.matroska."; }
    else if (CComQIPtr<ICDDAReaderFilter>(x.filter)) { x.family=L"Audio CD reader"; x.prefix=L"readers.cdda."; }
    else if (CComQIPtr<IVTSReader>(x.filter)) { x.family=L"DVD reader"; x.prefix=L"readers.vts."; }
    else if (CComQIPtr<IMpcAudioRendererFilter>(x.filter)) { x.family=L"MPC audio renderer"; x.prefix=L"av.mar_"; }
    x.owned=!x.prefix.IsEmpty() || !!CComQIPtr<ISpecifyPropertyPages2>(x.filter);
    if (x.family.IsEmpty()) x.family=x.owned ? L"Built-in filter" : L"External filter";
    CComQIPtr<ISpecifyPropertyPages> pages=x.filter;
    if (pages) { CAUUID ids{}; if (SUCCEEDED(pages->GetPages(&ids))) x.properties=ids.cElems>0; CoTaskMemFree(ids.pElems); }
}
}

extern "C" void mpc_active_close() { selected.reset(); selectedIndex=-1; items.clear(); graph.Release(); }
extern "C" const wchar_t* mpc_active_error() { return error; }
extern "C" int mpc_active_open() {
    mpc_active_close(); error.Empty();
    auto frame=AfxGetMainFrame();
    if (!ActiveFilters::graph(frame)) return 0;
    graph=ActiveFilters::graph(frame);
    CComPtr<IEnumFilters> e;
    if (FAILED(graph->EnumFilters(&e))) { error=L"Could not enumerate playback filters."; mpc_active_close(); return -1; }
    CComPtr<IBaseFilter> filter;
    while (e->Next(1,&filter,nullptr)==S_OK) {
        Item x{}; x.filter=filter;
        FILTER_INFO fi{}; if (SUCCEEDED(filter->QueryFilterInfo(&fi))) { x.name=fi.achName; if (fi.pGraph) fi.pGraph->Release(); }
        CLSID clsid{}; if (SUCCEEDED(filter->GetClassID(&clsid))) x.clsid=guid(clsid);
        classify(x); items.emplace_back(std::move(x)); filter.Release();
    }
    return int(items.size());
}
extern "C" int mpc_active_filter(int i, mpc_active_filter_info* out) {
    auto x=item(i); if (!x || !out) return 0;
    *out={x->name,x->clsid,x->family,x->owned,x->properties}; return 1;
}
extern "C" int mpc_active_select(int i) {
    selected.reset(); selectedIndex=-1; auto x=item(i); if (!x) return -1;
    try {
        selected=std::make_unique<Catalog>(AfxGetAppSettings(),canopy_defaults(),AfxGetMainFrame());
        selected->activeFilter=x->filter;
        if (x->prefix.Left(8)==L"readers.") catalog_readers(*selected);
        else if (x->prefix.Left(8)==L"decoder.") catalog_decoders(*selected);
        else if (x->prefix==L"videodec.") catalog_videodec(*selected);
        else if (x->prefix==L"av.mar_") catalog_av(*selected);
        auto& rows=selected->rows; CString prefix=x->prefix;
        rows.erase(std::remove_if(rows.begin(),rows.end(),[prefix](const Catalog::Row& r) { return prefix.IsEmpty() || r.id.Left(prefix.GetLength())!=prefix; }),rows.end());
        selectedIndex=i; return int(rows.size());
    } catch (CException* e) { e->Delete(); } catch (...) {}
    selected.reset(); error=L"Could not read filter settings."; return -1;
}
extern "C" int mpc_active_row(int i, mpc_active_row_info* out) {
    if (!selected || !item(selectedIndex) || !out || i<0 || size_t(i)>=selected->rows.size()) return 0;
    auto& r=selected->rows[i]; *out={r.id,r.group,r.label,r.help,r.disabled,r.value,r.factory,r.kind,int(r.choices.size())}; return 1;
}
extern "C" const wchar_t* mpc_active_choice(int i,int j) {
    if (!selected || !item(selectedIndex) || i<0 || size_t(i)>=selected->rows.size()) return nullptr;
    auto& c=selected->rows[i].choices; return j>=0 && size_t(j)<c.size()?c[j].GetString():nullptr;
}
extern "C" int mpc_active_set(const wchar_t* id,const wchar_t* value) {
    if (!selected || !item(selectedIndex) || !id || !value) return 0;
    try { for (auto& r:selected->rows) if (r.id==id) { error=r.disabled.IsEmpty()?r.write(value):r.disabled; return error.IsEmpty(); } }
    catch (CException* e) { e->Delete(); } catch (...) {}
    error=L"Could not apply filter settings."; return 0;
}
extern "C" int mpc_active_pins(int i,void* context,mpc_active_pin_visitor visit) {
    auto x=item(i); if (!x || !visit) return 0;
    CComPtr<IEnumPins> e; if (FAILED(x->filter->EnumPins(&e))) return 0;
    CComPtr<IPin> pin;
    while (e->Next(1,&pin,nullptr)==S_OK) {
        PIN_INFO pi{}; pin->QueryPinInfo(&pi); if (pi.pFilter) pi.pFilter->Release();
        CString peer, media; CComPtr<IPin> connected;
        if (SUCCEEDED(pin->ConnectedTo(&connected))) { PIN_INFO other{}; if (SUCCEEDED(connected->QueryPinInfo(&other))) { peer=other.achName; if(other.pFilter) { FILTER_INFO info{}; if(SUCCEEDED(other.pFilter->QueryFilterInfo(&info))) { peer=CString(info.achName)+L" / "+peer; if(info.pGraph)info.pGraph->Release(); } other.pFilter->Release(); } } }
        AM_MEDIA_TYPE mt{}; if (SUCCEEDED(pin->ConnectionMediaType(&mt))) { media=mediaDescription(mt); CoTaskMemFree(mt.pbFormat); if(mt.pUnk) mt.pUnk->Release(); }
        visit(context,pi.achName,int(pi.dir),peer,media); pin.Release();
    }
    return 1;
}
extern "C" int mpc_active_external_properties(int i) {
    auto x=item(i); if (!x) return 0;
    if (x->owned) { error=L"Built-in filter pages must be opened in the player."; return 0; }
    CComQIPtr<ISpecifyPropertyPages> pages=x->filter; if(!pages) { error=L"This filter has no property pages."; return 0; }
    CAUUID ids{}; if(FAILED(pages->GetPages(&ids))) { error=L"Could not obtain property pages."; return 0; }
    IUnknown* object=x->filter; HWND owner=GetActiveWindow(); if(!owner && AfxGetMainFrame()) owner=AfxGetMainFrame()->GetSafeHwnd();
    HRESULT hr=OleCreatePropertyFrame(owner,0,0,x->name,1,&object,ids.cElems,ids.pElems,0,0,nullptr); CoTaskMemFree(ids.pElems);
    if(FAILED(hr)) { error=L"Could not open the external filter properties."; return 0; } return 1;
}
