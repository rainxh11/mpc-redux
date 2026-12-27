// Settings from the built-in splitter and reader property pages.
#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "DSUtil/DSUtil.h"
#include "filters/parser/AviSplitter/AviSplitter.h"
#include "filters/parser/MpegSplitter/MpegSplitter.h"
#include "filters/parser/MatroskaSplitter/MatroskaSplitter.h"
#include "filters/reader/CDDAReader/CDDAReader.h"
#include "filters/reader/VTSReader/VTSReader.h"

namespace {
template<class Filter, class Interface>
CComQIPtr<Interface> makeReader() {
 HRESULT hr = E_FAIL;
 CUnknown* object = CreateInstance<Filter>(nullptr, &hr);
 if (!object) return {};
 CComPtr<IUnknown> unknown = (IUnknown*)(INonDelegatingUnknown*)object;
 if (FAILED(hr)) return {};
 return CComQIPtr<Interface>(unknown);
}
CString failure(HRESULT hr) {
 if (SUCCEEDED(hr)) return CString();
 CString error; error.Format(L"Could not apply the filter setting (0x%08X).", static_cast<unsigned>(hr));
 return error;
}
}

void catalog_readers(Catalog& c) {
 CComQIPtr<IAviSplitterFilter> avi; if (c.activeFilter) avi = c.activeFilter; else avi = makeReader<CAviSplitterFilter, IAviSplitterFilter>();
 CComQIPtr<IMpegSplitterFilter> mpeg; if (c.activeFilter) mpeg = c.activeFilter; else mpeg = makeReader<CMpegSplitterFilter, IMpegSplitterFilter>();
 CComQIPtr<IMatroskaSplitterFilter> mkv; if (c.activeFilter) mkv = c.activeFilter; else mkv = makeReader<CMatroskaSplitterFilter, IMatroskaSplitterFilter>();
 CComQIPtr<ICDDAReaderFilter> cdda; if (c.activeFilter) cdda = c.activeFilter; else cdda = makeReader<CCDDAReader, ICDDAReaderFilter>();
 CComQIPtr<IVTSReader> vts; if (c.activeFilter) vts = c.activeFilter; else vts = makeReader<CVTSReader, IVTSReader>();
 // The instances share their settings through the player profile, just as the
 // native property pages do. Keep each instance alive in its row callbacks.
#define READER_BOOL(ptr, id, label, getter, setter, def) \
 do { auto& row = c.toggle(id, label, ptr ? !!ptr->getter() : def, def, [ptr](bool value) { \
  if (!ptr) return CString(L"The filter settings are unavailable."); \
  HRESULT hr = ptr->setter(value ? TRUE : FALSE); if (SUCCEEDED(hr)) hr = ptr->Apply(); return failure(hr); \
 }); if (!ptr) row.disabled = L"The filter settings are unavailable."; } while (false)
 c.group = L"Internal filters › AVI splitter";
 READER_BOOL(avi,L"readers.avi.interleaved",L"Support poorly interleaved AVI files",GetBadInterleavedSuport,SetBadInterleavedSuport,true);
 READER_BOOL(avi,L"readers.avi.reindex",L"Reindex broken AVI files",GetReindex,SetReindex,true);
 c.group = L"Internal filters › MPEG splitter";
 READER_BOOL(mpeg,L"readers.mpeg.forced_subtitles",L"Forced subtitles only",GetForcedSub,SetForcedSub,false);
 READER_BOOL(mpeg,L"readers.mpeg.empty_subtitle_pin",L"Create an empty subtitle pin",GetSubEmptyPin,SetSubEmptyPin,false);
 READER_BOOL(mpeg,L"readers.mpeg.mvc",L"Support MVC extension",GetSupportMVCExtension,SetSupportMVCExtension,true);
 auto& truehd = c.choice(L"readers.mpeg.truehd",L"TrueHD output",mpeg ? mpeg->GetTrueHD() : 0,0,{L"TrueHD",L"AC-3"},[mpeg](int value) {
  if (!mpeg) return CString(L"The filter settings are unavailable.");
  if (value < 0 || value > 1) return CString(L"Invalid TrueHD output selection.");
  HRESULT hr=mpeg->SetTrueHD(value); if (SUCCEEDED(hr)) hr=mpeg->Apply(); return failure(hr);
 });
 if (!mpeg) truehd.disabled=L"The filter settings are unavailable.";
 c.group = L"Internal filters › Matroska splitter";
 READER_BOOL(mkv,L"readers.matroska.fonts",L"Load embedded fonts",GetLoadEmbeddedFonts,SetLoadEmbeddedFonts,true);
 READER_BOOL(mkv,L"readers.matroska.duration",L"Calculate duration",GetCalcDuration,SetCalcDuration,false);
 READER_BOOL(mkv,L"readers.matroska.reindex",L"Reindex files without cues",GetReindex,SetReindex,true);
 c.group = L"Internal filters › Audio CD reader";
 READER_BOOL(cdda,L"readers.cdda.text",L"Read CD text information",GetReadTextInfo,SetReadTextInfo,true);
 c.group = L"Internal filters › DVD title set reader";
 READER_BOOL(vts,L"readers.vts.title",L"Enable title selection",GetEnableTitleSelection,SetEnableTitleSelection,false);
 // The upstream control is deliberately disabled.
 c.rows.back().disabled=L"Title selection is disabled by the built-in reader.";
#undef READER_BOOL
}
