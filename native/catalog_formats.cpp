#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "settings_dialogs.h"
#include "PPageFormats.h"
#include "MultiMonitor.h"
#include "PPageInternalFilters.h"
#include "PPageExternalFilters.h"
#include "FakeFilterMapper2.h"
#include "FGFilter.h"
#include "filters/filters/InternalPropertyPage.h"
#include "SelectMediaType.h"
#include "DSUtil/DSUtil.h"
#include "DSUtil/SysVersion.h"
#include <dmoreg.h>
#include <wmcodecdsp.h>
#include <moreuuids.h>
#include "folder_actions.h"

namespace {
static const std::vector<GUID> s_MajorTypes = {
	MEDIATYPE_NULL,
	MEDIATYPE_Video,
	MEDIATYPE_Audio,
	MEDIATYPE_Text,
	MEDIATYPE_Midi,
	MEDIATYPE_Stream,
	MEDIATYPE_Interleaved,
	MEDIATYPE_File,
	MEDIATYPE_ScriptCommand,
	MEDIATYPE_AUXLine21Data,
	MEDIATYPE_VBI,
	MEDIATYPE_Timecode,
	MEDIATYPE_LMRT,
	MEDIATYPE_URL_STREAM,
	MEDIATYPE_MPEG1SystemStream,
	MEDIATYPE_AnalogVideo,
	MEDIATYPE_AnalogAudio,
	MEDIATYPE_MPEG2_PACK,
	MEDIATYPE_MPEG2_PES,
	MEDIATYPE_MPEG2_SECTIONS,
	MEDIATYPE_DVD_ENCRYPTED_PACK,
	MEDIATYPE_DVD_NAVIGATION,
};

static const std::vector<GUID> s_SubTypes = {
	MEDIASUBTYPE_None,
	MEDIASUBTYPE_YUY2,
	MEDIASUBTYPE_MJPG,
	MEDIASUBTYPE_MJPA,
	MEDIASUBTYPE_MJPB,
	MEDIASUBTYPE_TVMJ,
	MEDIASUBTYPE_WAKE,
	MEDIASUBTYPE_CFCC,
	MEDIASUBTYPE_IJPG,
	MEDIASUBTYPE_Plum,
	MEDIASUBTYPE_DVCS,
	MEDIASUBTYPE_DVSD,
	MEDIASUBTYPE_MDVF,
	MEDIASUBTYPE_RGB1,
	MEDIASUBTYPE_RGB4,
	MEDIASUBTYPE_RGB8,
	MEDIASUBTYPE_RGB565,
	MEDIASUBTYPE_RGB555,
	MEDIASUBTYPE_RGB24,
	MEDIASUBTYPE_RGB32,
	MEDIASUBTYPE_ARGB1555,
	MEDIASUBTYPE_ARGB4444,
	MEDIASUBTYPE_ARGB32,
	MEDIASUBTYPE_A2R10G10B10,
	MEDIASUBTYPE_A2B10G10R10,
	MEDIASUBTYPE_AYUV,
	MEDIASUBTYPE_AI44,
	MEDIASUBTYPE_IA44,
	MEDIASUBTYPE_YV12,
	MEDIASUBTYPE_NV12,
	MEDIASUBTYPE_IMC1,
	MEDIASUBTYPE_IMC2,
	MEDIASUBTYPE_IMC3,
	MEDIASUBTYPE_IMC4,
	MEDIASUBTYPE_Overlay,
	MEDIASUBTYPE_MPEG1Packet,
	MEDIASUBTYPE_MPEG1Payload,
	MEDIASUBTYPE_MPEG1AudioPayload,
	MEDIASUBTYPE_MPEG1System,
	MEDIASUBTYPE_MPEG1VideoCD,
	MEDIASUBTYPE_MPEG1Video,
	MEDIASUBTYPE_MPEG1Audio,
	MEDIASUBTYPE_Avi,
	MEDIASUBTYPE_Asf,
	MEDIASUBTYPE_QTMovie,
	MEDIASUBTYPE_QTRpza,
	MEDIASUBTYPE_QTSmc,
	MEDIASUBTYPE_QTRle,
	MEDIASUBTYPE_QTJpeg,
	MEDIASUBTYPE_PCMAudio_Obsolete,
	MEDIASUBTYPE_PCM,
	MEDIASUBTYPE_WAVE,
	MEDIASUBTYPE_AU,
	MEDIASUBTYPE_AIFF,
	MEDIASUBTYPE_dvsd,
	MEDIASUBTYPE_dvhd,
	MEDIASUBTYPE_dvsl,
	MEDIASUBTYPE_dv25,
	MEDIASUBTYPE_dv50,
	MEDIASUBTYPE_dvh1,
	MEDIASUBTYPE_Line21_BytePair,
	MEDIASUBTYPE_Line21_GOPPacket,
	MEDIASUBTYPE_Line21_VBIRawData,
	MEDIASUBTYPE_TELETEXT,
	MEDIASUBTYPE_DRM_Audio,
	MEDIASUBTYPE_IEEE_FLOAT,
	MEDIASUBTYPE_DOLBY_AC3_SPDIF,
	MEDIASUBTYPE_RAW_SPORT,
	MEDIASUBTYPE_SPDIF_TAG_241h,
	MEDIASUBTYPE_DssVideo,
	MEDIASUBTYPE_DssAudio,
	MEDIASUBTYPE_VPVideo,
	MEDIASUBTYPE_VPVBI,
	MEDIASUBTYPE_ATSC_SI,
	MEDIASUBTYPE_DVB_SI,
	MEDIASUBTYPE_MPEG2DATA,
	MEDIASUBTYPE_MPEG2_VIDEO,
	MEDIASUBTYPE_MPEG2_PROGRAM,
	MEDIASUBTYPE_MPEG2_TRANSPORT,
	MEDIASUBTYPE_MPEG2_TRANSPORT_STRIDE,
	MEDIASUBTYPE_MPEG2_AUDIO,
	MEDIASUBTYPE_DOLBY_AC3,
	MEDIASUBTYPE_DVD_SUBPICTURE,
	MEDIASUBTYPE_DVD_LPCM_AUDIO,
	MEDIASUBTYPE_DTS,
	MEDIASUBTYPE_SDDS,
	MEDIASUBTYPE_DVD_NAVIGATION_PCI,
	MEDIASUBTYPE_DVD_NAVIGATION_DSI,
	MEDIASUBTYPE_DVD_NAVIGATION_PROVIDER,
	MEDIASUBTYPE_I420,
	MEDIASUBTYPE_WAVE_DOLBY_AC3,
	MEDIASUBTYPE_DTS2,
};

CString guidText(const GUID& g) { wchar_t b[40] = {}; StringFromGUID2(g, b, _countof(b)); return b; }
CString filterName(const FilterOverride& f) { return f.name.IsEmpty() ? CString(f.dispname) : f.name; }
using Filters = std::list<std::unique_ptr<FilterOverride>>;
Filters::iterator findFilter(Filters& fs, const FilterOverride* f) {
 return std::find_if(fs.begin(), fs.end(), [f](const auto& p) { return p.get() == f; });
}
CString stale() { return L"The filter has changed; reopen this setting."; }
// These inputs go through GPUI before the native graph can play them. Keep
// them out of MPC's automatic directory scan and bulk media registration.
struct StreamFormat { LPCWSTR ext, label; filetype_t type; };
constexpr StreamFormat streamFormats[] = {
 {L".torrent", L"BitTorrent files (.torrent)", TPlaylist},
 {L".zip", L"ZIP archives (.zip)", TVideo},
 {L".rar", L"RAR archives (.rar)", TVideo},
};
bool registerStreamFormat(StreamFormat fmt, const CAppSettings& s) {
 return CPPageFormats::RegisterApp()
     && CPPageFormats::RegisterExt(fmt.ext, fmt.label, fmt.type, false, s.bAssociatedWithIcons);
}
CString associate(CMediaFormatCategory& category, bool on, CAppSettings& s) {
 if (on && !CPPageFormats::RegisterApp()) return L"Could not register the application. Administrator privileges may be required.";
 CString exts = category.GetExtsWithPeriod(); int pos = 0; bool ok = true;
 for (CString ext = exts.Tokenize(L" ", pos); !ext.IsEmpty(); ext = exts.Tokenize(L" ", pos)) {
  if (on) ok = CPPageFormats::RegisterExt(ext, category.GetDescription(), category.GetFileType(), s.bSetContextFiles, s.bAssociatedWithIcons) && ok;
  else ok = CPPageFormats::UnRegisterExt(ext) && ok;
 }
 SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, nullptr, nullptr);
 return ok ? CString() : CString(L"Some file associations could not be changed. Administrator privileges may be required.");
}
bool associated(const CMediaFormatCategory& category) {
 CString exts = category.GetExtsWithPeriod(); int pos = 0; bool found = false;
 for (CString ext = exts.Tokenize(L" ", pos); !ext.IsEmpty(); ext = exts.Tokenize(L" ", pos)) {
  found = true; if (!CPPageFormats::IsRegistered(ext)) return false;
 }
 return found;
}
CString changeExtensions(CMediaFormatCategory& category, CString value, CAppSettings& settings) {
 CMediaFormatCategory old=category; bool wasAssociated=associated(old); category.SetExts(value);
 bool ok=true; CString oldExts=old.GetExtsWithPeriod(); int pos=0;
 for (CString ext=oldExts.Tokenize(L" ",pos); !ext.IsEmpty(); ext=oldExts.Tokenize(L" ",pos))
  if (!category.FindExt(ext) && CPPageFormats::IsRegistered(ext)) ok=CPPageFormats::UnRegisterExt(ext) && ok;
 if (wasAssociated) {
  CString exts=category.GetExtsWithPeriod(); pos=0;
  for (CString ext=exts.Tokenize(L" ",pos); !ext.IsEmpty(); ext=exts.Tokenize(L" ",pos))
   if (!old.FindExt(ext)) ok=CPPageFormats::RegisterExt(ext,category.GetDescription(),category.GetFileType(),settings.bSetContextFiles,settings.bAssociatedWithIcons) && ok;
 }
 SHChangeNotify(SHCNE_ASSOCCHANGED,SHCNF_IDLIST,nullptr,nullptr);
 return ok ? CString() : CString(L"Some file associations could not be updated. Administrator privileges may be required.");
}
CString prop(FilterOverride* f, HWND owner) {
 const CString title = filterName(*f);
 CComPtr<IBaseFilter> bf;
 if (f->type == FilterOverride::REGISTERED) { CStringW name; if (!CreateFilter(f->dispname, &bf, name)) return L"Unable to create this filter."; }
 else if (FAILED(LoadExternalFilter(f->path, f->clsid, &bf))) return L"Unable to load this filter.";
 if (CComQIPtr<ISpecifyPropertyPages2>(bf)) return L"Built-in filter properties are available in the player settings.";
 CComPtr<IFilterGraph> graph;
 if (SUCCEEDED(graph.CoCreateInstance(CLSID_FilterGraph))) graph->AddFilter(bf, L"");
 return settings_dialogs::properties(owner, bf, title);
}
}

bool canopy_unregister_stream_formats() {
 bool ok = true;
 for (const auto& fmt : streamFormats) ok = CPPageFormats::UnRegisterExt(fmt.ext) && ok;
 return ok;
}

// The elevated editor runs before creating an MFC frame. Its profile is
// independent of the main player and only changed format keys are written.
extern "C" int canopy_start_formats(uintptr_t monitor);
extern "C" void canopy_release_catalog();

namespace {
HANDLE formatsEditor = nullptr;

struct FormatFlags {
 LPCWSTR key;
 bool CAppSettings::*member;
};
constexpr FormatFlags formatFlags[] = {
 {IDS_RS_ASSOCIATED_WITH_ICON, &CAppSettings::bAssociatedWithIcons},
 {IDS_RS_CONTEXTFILES, &CAppSettings::bSetContextFiles},
 {IDS_RS_CONTEXTDIR, &CAppSettings::bSetContextDir},
};

// INI profiles cache a complete document, including unrelated changes in
// the player. Read a fresh copy for the handoff even within the cache TTL.
template<class Action> bool withFormatProfile(Action action) {
 auto& active = AfxGetProfile();
 if (active.GetSettingsLocation() == SETS_REGISTRY) return action(active);
 CProfile disk;
 if (disk.GetIniPath().CompareNoCase(active.GetIniPath()) != 0) return false;
 return action(disk);
}

CString openFormatEditor(CAppSettings& s, HWND owner) {
 if (formatsEditor) return L"The administrator Formats window is already open.";
 wchar_t exe[MAX_PATH]{};
 const auto length = GetModuleFileNameW(nullptr, exe, MAX_PATH);
 if (!length || length >= MAX_PATH) return L"Could not locate the player.";
 CString args;
 args.Format(L"/new /adminoption %d", IDD_PPAGEFORMATS);
 const auto display = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
 CMonitors monitors;
 for (int i = 0; i < monitors.GetCount(); ++i) {
  if (monitors.GetMonitor(i) == display) {
   args.AppendFormat(L" /monitor %d", i + 1);
   break;
  }
 }
 // The editor should see changes made in this session before elevation.
 s.SaveFormats();
 AfxGetProfile().Flush(false);
 SHELLEXECUTEINFOW info{};
 info.cbSize = sizeof(info);
 info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
 info.hwnd = owner;
 info.lpVerb = L"runas";
 info.lpFile = exe;
 info.lpParameters = args;
 info.nShow = SW_SHOWNORMAL;
 if (!ShellExecuteExW(&info)) {
  return GetLastError() == ERROR_CANCELLED ? CString() : CString(L"Could not open administrator settings.");
 }
 if (!info.hProcess) return L"Could not track the administrator Formats window.";
 formatsEditor = info.hProcess;
 return {};
}
}

int canopy_run_formats(CAppSettings& s, HMONITOR display) {
 const bool before[] = {s.bAssociatedWithIcons, s.bSetContextFiles, s.bSetContextDir};
 static_assert(_countof(before) == _countof(formatFlags));
 std::vector<CString> extensions;
 for (const auto& category : s.m_Formats) extensions.push_back(category.GetExts());
 const int status = canopy_start_formats(reinterpret_cast<uintptr_t>(display));
 canopy_release_catalog();
 if (status || extensions.size() != s.m_Formats.size()) return 1;
 const bool saved = withFormatProfile([&](CProfile& profile) {
  bool ok = true;
  for (size_t i = 0; i < _countof(formatFlags); ++i) {
   const auto& flag = formatFlags[i];
   const bool value = s.*(flag.member);
   if (before[i] != value) ok = profile.WriteBool(IDS_R_SETTINGS, flag.key, value) && ok;
  }
  for (size_t i = 0; i < extensions.size(); ++i) {
   const auto& category = s.m_Formats[i];
   const CString value = category.GetExts();
   if (extensions[i] != value) ok = profile.WriteString(IDS_R_FILEFORMATS, category.GetLabel(), value) && ok;
  }
  profile.Flush(false);
  return ok;
 });
 return saved ? 0 : 1;
}

// Called by the regular player's command pump, including when Settings
// has closed. Never block the STA while a separate process is editing.
bool canopy_formats_closed() {
 if (!formatsEditor || WaitForSingleObject(formatsEditor, 0) == WAIT_TIMEOUT) return false;
 CloseHandle(formatsEditor);
 formatsEditor = nullptr;
 auto& s = AfxGetAppSettings();
 withFormatProfile([&](CProfile& profile) {
  for (auto flag : formatFlags) profile.ReadBool(IDS_R_SETTINGS, flag.key, s.*(flag.member));
  for (auto& category : s.m_Formats) {
   CString value;
   if (profile.ReadString(IDS_R_FILEFORMATS, category.GetLabel(), value)) category.SetExts(value);
  }
  return true;
 });
 // Merge into any dirty INI cache before a later player save can flush it.
 if (AfxGetProfile().GetSettingsLocation() != SETS_REGISTRY) s.SaveFormats();
 return true;
}

void catalog_formats(Catalog& c, bool formatsOnly) {
 auto& s = c.s;
 const auto first = c.rows.size();
 c.group = L"Formats";
 if (!formatsOnly && !IsUserAnAdmin()) {
  c.dialog(L"formats.admin", L"Open Formats as administrator", true, [&s](HWND owner) {
   return openFormatEditor(s, owner);
  }).help=L"Open a separate Formats window to change system file associations.";
 }
 for (size_t i = 0; i < s.m_Formats.size(); ++i) {
  auto& fmt = s.m_Formats[i]; CString id; id.Format(L"formats.category.%zu", i);
  c.group = L"Formats › " + fmt.GetDescription();
  CString factory = i < c.defaults.m_Formats.size() ? c.defaults.m_Formats[i].GetExts() : fmt.GetBackupExts();
  c.text(id + L".extensions", L"Extensions", fmt.GetExts(), factory, [&s, i](CString v) { return changeExtensions(s.m_Formats[i],v,s); });
  c.action(id + L".reset", L"Restore default extensions", false, [&s, i]() { return changeExtensions(s.m_Formats[i],s.m_Formats[i].GetBackupExts(),s); });
  c.toggle(id + L".association", L"Show in Open with", associated(fmt), false, [&s, i](bool v) { return associate(s.m_Formats[i], v, s); })
    .help=L"Register MPC-REDUX for these extensions. Choose the default player in Windows Settings.";
 }
 c.group = L"Formats";
 c.action(L"formats.default_apps",L"Open Windows default app settings",false,[]() { return SUCCEEDED(CPPageFormats::RegisterUI()) ? CString() : CString(L"Could not open Windows Settings."); });
 for (const auto& fmt : streamFormats) {
  c.toggle(CString(L"formats.open_with") + fmt.ext, fmt.label, CPPageFormats::IsRegistered(fmt.ext), false,
   [fmt, &s](bool enabled) {
    bool ok = enabled ? registerStreamFormat(fmt, s) : CPPageFormats::UnRegisterExt(fmt.ext);
    SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, nullptr, nullptr);
    return ok ? CString() : CString(L"Unable to change Open with. Administrator privileges may be required.");
   }).help = L"Show MPC-REDUX in Open with. This does not change the default app.";
 }
 for (int mode = 0; mode < 4; ++mode) {
  static const wchar_t* names[] = {L"Register all media formats",L"Register video formats",L"Register audio formats",L"Remove all associations"};
  CString id; id.Format(L"formats.bulk.%d", mode);
  c.action(id, names[mode], true, [&s, mode]() {
   CString error;
   if (mode == 3 && !canopy_unregister_stream_formats()) error = L"Unable to remove some Open with entries.";
   for (auto& f : s.m_Formats) if (mode == 0 || mode == 3 || (mode == 1 && f.GetFileType() == TVideo) || (mode == 2 && f.GetFileType() == TAudio)) {
    CString e = associate(f, mode != 3, s);
    if (!e.IsEmpty()) error = e;
   }
   return error;
  });
 }
 c.toggle(L"formats.context.files",L"Show file context menu actions",s.bSetContextFiles,c.defaults.bSetContextFiles,[&s](bool v) { s.bSetContextFiles=v; return CString(); });
 c.toggle(L"formats.context.directories",L"Show folder context menu actions",s.bSetContextDir,c.defaults.bSetContextDir,[&s](bool v) { s.bSetContextDir=v; return CString(); });
 c.toggle(L"formats.icons",L"Use associated file icons",s.bAssociatedWithIcons,c.defaults.bAssociatedWithIcons,[&s](bool v) { s.bAssociatedWithIcons=v; return CString(); });
 c.action(L"formats.apply_shell",L"Apply shell integration settings",true,[&s]() {
  bool ok=true;
  for (const auto& fmt : streamFormats) {
   if (CPPageFormats::IsRegistered(fmt.ext) && !registerStreamFormat(fmt,s)) ok=false;
  }
  for (auto& fmt:s.m_Formats) {
   CString exts = fmt.GetExtsWithPeriod(); int pos = 0;
   for (CString ext = exts.Tokenize(L" ", pos); !ext.IsEmpty(); ext = exts.Tokenize(L" ", pos)) {
    if (CPPageFormats::IsRegistered(ext) && !CPPageFormats::RegisterExt(ext, fmt.GetDescription(),
        fmt.GetFileType(), s.bSetContextFiles, s.bAssociatedWithIcons)) ok=false;
   }
  }
  CRegKey key;
  if (CPPageFormats::ShellExtExists()) {
   for (HKEY root : {HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE}) {
    if (key.Create(root,shellExtKeyName)!=ERROR_SUCCESS) { ok=false; continue; }
    key.SetStringValue(L"Play",ResStr(IDS_OPEN_WITH_MPC)); key.SetStringValue(L"Add",ResStr(IDS_ADD_TO_PLAYLIST));
    key.SetDWORDValue(L"ShowFiles",s.bSetContextFiles); key.SetDWORDValue(L"ShowDir",s.bSetContextDir); key.SetDWORDValue(IDS_RS_MULTIINST,s.iMultipleInst); key.Close();
   }
   CPPageFormats::UnRegisterShellExt(ShellExt); if (SysVersion::IsW64()) CPPageFormats::UnRegisterShellExt(ShellExt64);
   ok=CPPageFormats::RegisterShellExt(ShellExt) && ok; if (SysVersion::IsW64()) ok=CPPageFormats::RegisterShellExt(ShellExt64) && ok;
  } else {
   ok = SetPlayerFolderActions(HKEY_CLASSES_ROOT, s.bSetContextDir) && ok;
  }
  SHChangeNotify(SHCNE_ASSOCCHANGED,SHCNF_IDLIST,nullptr,nullptr);
  return ok ? CString() : CString(L"Some shell settings could not be applied. Administrator privileges may be required.");
 });
 const CPPageFormats::autoplay_t autoplay[] = {CPPageFormats::AP_VIDEO,CPPageFormats::AP_MUSIC,CPPageFormats::AP_AUDIOCD,CPPageFormats::AP_DVDMOVIE};
 const wchar_t* autoplayNames[] = {L"Autoplay video",L"Autoplay music",L"Autoplay audio CDs",L"Autoplay DVD and Blu-ray movies"};
 for (int i=0;i<4;++i) { auto kind=autoplay[i]; CString id; id.Format(L"formats.autoplay.%d",i);
  c.toggle(id,autoplayNames[i],CPPageFormats::IsAutoPlayRegistered(kind),false,[kind](bool v) { CPPageFormats::AddAutoPlayToRegistry(kind,v); if(kind==CPPageFormats::AP_DVDMOVIE) CPPageFormats::AddAutoPlayToRegistry(CPPageFormats::AP_BDMOVIE,v); return CPPageFormats::IsAutoPlayRegistered(kind)==v ? CString() : CString(L"Unable to change autoplay registration."); });
 }
 if (formatsOnly) return;
 if (formatsEditor) {
  for (size_t i = first; i < c.rows.size(); ++i)
   c.rows[i].disabled = L"Close the administrator Formats window to edit these settings here.";
 }
 c.group = L"External filters";
 c.dialog(L"formats.external.add_file", L"Add filters from file", false, [&s](HWND owner) {
  const COMDLG_FILTERSPEC filter{L"DirectShow filters (*.ax;*.dll)", L"*.ax;*.dll"};
  CString path;
  auto error = settings_dialogs::pick(owner, L"Add DirectShow filters", s.strLastOpenFilterDir, path, &filter);
  if (!error.IsEmpty() || path.IsEmpty()) return error;
  CFilterMapper2 mapper(false); mapper.Register(path);
  if (mapper.m_filters.empty()) return CString(L"No DirectShow filters were found in this file.");
  for (const auto& f : mapper.m_filters) if (IsSupportedExternalVideoRenderer(f->clsid)) return CString(L"Select video renderers in Video settings.");
  s.strLastOpenFilterDir = GetAddSlash(GetFolderPath(path)); s.m_ExternalFilters.splice(s.m_ExternalFilters.end(), mapper.m_filters); return CString();
 });
 // Each registered filter is selectable directly, without opening the old filter chooser.
 struct Registered { CString name; CStringW display; };
 std::vector<Registered> registered;
 const CLSID categories[] = { CLSID_LegacyAmFilterCategory, DMOCATEGORY_VIDEO_EFFECT, DMOCATEGORY_AUDIO_EFFECT };
 CComPtr<ICreateDevEnum> devices;
 if (SUCCEEDED(devices.CoCreateInstance(CLSID_SystemDeviceEnum))) for (const auto& category : categories) {
  CComPtr<IEnumMoniker> enumerator; if (devices->CreateClassEnumerator(category, &enumerator, 0) != S_OK) continue;
  CComPtr<IMoniker> moniker;
  while (enumerator->Next(1, &moniker, nullptr) == S_OK) { CFGFilterRegistry fg(moniker); if (!fg.GetName().IsEmpty() && !IsSupportedExternalVideoRenderer(fg.GetCLSID())) registered.push_back({fg.GetName(), fg.GetDisplayName()}); moniker.Release(); }
 }
 if (!registered.empty()) {
  Catalog::Labels labels = {L"Choose a registered filter"}; for (const auto& f : registered) labels.push_back(f.name);
  c.choice(L"formats.external.add_registered", L"Add registered filter", 0, 0, labels, [&s, registered](int i) { if (i <= 0 || static_cast<size_t>(i) > registered.size()) return CString(); CFGFilterRegistry fg(registered[i-1].display); if (fg.GetName().IsEmpty()) return CString(L"The filter is no longer available."); auto f = std::make_unique<FilterOverride>(); f->type=FilterOverride::REGISTERED; f->name=fg.GetName(); f->dispname=fg.GetDisplayName(); f->clsid=fg.GetCLSID(); f->guids=fg.GetTypes(); f->dwMerit=fg.GetMeritForDirectShow(); f->iLoadType=FilterOverride::MERIT; s.m_ExternalFilters.emplace_back(std::move(f)); return CString(); });
 }
 std::map<CString, int> occurrences;
 for (const auto& item : s.m_ExternalFilters) {
  FilterOverride* f = item.get();
  CString identity = guidText(f->clsid) + L"|" + CString(f->dispname) + L"|" + f->path;
  unsigned long long hash=14695981039346656037ULL;
  for (int j=0;j<identity.GetLength();++j) { hash ^= static_cast<unsigned short>(identity[j]); hash *= 1099511628211ULL; }
  CString base; base.Format(L"formats.external.%016llx",hash); int occurrence=occurrences[base]++;
  CString id=base; if (occurrence) { CString suffix; suffix.Format(L".%d",occurrence); id+=suffix; } c.group = L"External filters › " + filterName(*f);
  auto exists = [&s,f]() { return findFilter(s.m_ExternalFilters,f) != s.m_ExternalFilters.end(); };
  c.toggle(id+L".enabled",L"Enabled",!f->fDisabled,true,[exists,f](bool v) { if (!exists()) return stale(); f->fDisabled=!v; return CString(); });
  Catalog::Labels loads = {L"Prefer",L"Block",L"Use merit"};
  c.choice(id+L".load",L"Loading behavior",f->iLoadType,FilterOverride::PREFERRED,loads,[exists,f](int v) { if (!exists()) return stale(); if (v == FilterOverride::BLOCK && f->type == FilterOverride::EXTERNAL) return CString(L"External file filters cannot be blocked."); f->iLoadType=v; return CString(); });
  CString merit; merit.Format(L"%08X",f->dwMerit);
  c.text(id+L".merit",L"Merit (hexadecimal)",merit,merit,[exists,f](CString v) { if (!exists()) return stale(); v.Trim(); if (v.IsEmpty() || v.GetLength()>8 || v.SpanIncluding(L"0123456789abcdefABCDEF").GetLength()!=v.GetLength()) return CString(L"Enter up to eight hexadecimal digits."); f->dwMerit=wcstoul(v,nullptr,16); return CString(); });
  c.dialog(id+L".properties",L"Filter properties",false,[exists,f](HWND owner) { return exists() ? prop(f,owner) : stale(); });
  c.action(id+L".remove",L"Remove filter",true,[&s,f]() { auto it=findFilter(s.m_ExternalFilters,f); if (it==s.m_ExternalFilters.end()) return stale(); s.m_ExternalFilters.erase(it); return CString(); });
  c.action(id+L".up",L"Move up",false,[&s,f]() { auto& fs=s.m_ExternalFilters; auto it=findFilter(fs,f); if(it==fs.end()) return stale(); if(it!=fs.begin()) fs.splice(std::prev(it),fs,it); return CString(); });
  c.action(id+L".down",L"Move down",false,[&s,f]() { auto& fs=s.m_ExternalFilters; auto it=findFilter(fs,f); if(it==fs.end()) return stale(); auto next=std::next(it); if(next!=fs.end()) fs.splice(std::next(next),fs,it); return CString(); });
  c.action(id+L".reset_types",L"Reset media types",false,[exists,f]() { if(!exists()) return stale(); if(f->type==FilterOverride::REGISTERED) { CFGFilterRegistry fg(f->dispname); if(fg.GetName().IsEmpty()) return CString(L"Filter is unavailable."); f->guids=fg.GetTypes(); } else { CFilterMapper2 mapper(false); mapper.Register(f->path); for(const auto& p:mapper.m_filters) if(p->clsid==f->clsid) { f->guids=p->guids; return CString(); } return CString(L"Filter is unavailable."); } return CString(); });
  Catalog::Labels majorLabels={L"Choose a major type"}; for(const auto& g:s_MajorTypes) majorLabels.push_back(GetMediaTypeName(g));
  c.choice(id+L".add_major",L"Add major type",0,0,majorLabels,[exists,f](int n) {
   if(!exists()) return stale(); if(n<=0 || static_cast<size_t>(n)>s_MajorTypes.size()) return CString(); GUID major=s_MajorTypes[n-1];
   for(auto it=f->guids.begin();it!=f->guids.end();) { GUID m=*it++; if(it==f->guids.end()) break; ++it; if(m==major) return CString(L"This major type already exists."); }
   f->guids.push_back(major); f->guids.push_back(GUID_NULL); return CString();
  });
  std::vector<GUID> majors; for(auto it=f->guids.begin();it!=f->guids.end();) { GUID m=*it++; if(it==f->guids.end()) break; ++it; if(std::find(majors.begin(),majors.end(),m)==majors.end()) majors.push_back(m); }
  for(const auto& major:majors) {
   CString majorId=id+L".major."+guidText(major); CString label=GetMediaTypeName(major);
   Catalog::Labels subs={L"Choose a subtype"}; for(const auto& sub:s_SubTypes) subs.push_back(GetMediaTypeName(sub));
   c.choice(majorId+L".add",L"Add subtype to "+label,0,0,subs,[exists,f,major](int n) {
    if(!exists()) return stale(); if(n<=0 || static_cast<size_t>(n)>s_SubTypes.size()) return CString(); GUID sub=s_SubTypes[n-1]; bool found=false;
    for(auto it=f->guids.begin();it!=f->guids.end();) { GUID m=*it++; if(it==f->guids.end()) break; GUID t=*it++; if(m==major) { found=true; if(t==sub) return CString(L"This subtype already exists."); } }
    if(!found) return stale(); f->guids.push_back(major); f->guids.push_back(sub); return CString();
   });
   c.action(majorId+L".delete",L"Remove major type "+label,true,[exists,f,major]() {
    if(!exists()) return stale(); for(auto it=f->guids.begin();it!=f->guids.end();) { auto first=it++; if(it==f->guids.end()) break; auto second=it++; if(*first==major) { f->guids.erase(first); f->guids.erase(second); } } return CString();
   });
   std::vector<GUID> seen; for(auto it=f->guids.begin();it!=f->guids.end();) { GUID m=*it++; if(it==f->guids.end()) break; GUID sub=*it++; if(m!=major || std::find(seen.begin(),seen.end(),sub)!=seen.end()) continue; seen.push_back(sub);
    c.action(majorId+L".sub."+guidText(sub),L"Remove "+label+L" / "+GetMediaTypeName(sub),true,[exists,f,major,sub]() {
     if(!exists()) return stale(); int count=0; for(auto p=f->guids.begin();p!=f->guids.end();) { GUID m=*p++; if(p==f->guids.end()) break; ++p; if(m==major) ++count; }
     for(auto p=f->guids.begin();p!=f->guids.end();) { auto a=p++; if(p==f->guids.end()) break; auto b=p++; if(*a==major && *b==sub) { if(count==1) *b=GUID_NULL; else { f->guids.erase(a); f->guids.erase(b); } break; } } return CString();
    });
   }
  }
  CString types; for (const auto& g : f->guids) { if(!types.IsEmpty()) types += L" "; types += guidText(g); }
  c.text(id+L".types",L"Media type GUID pairs",types,types,[exists,f](CString v) { if(!exists()) return stale(); std::list<GUID> parsed; int pos=0; for(CString part=v.Tokenize(L" ,;\r\n\t",pos); !part.IsEmpty(); part=v.Tokenize(L" ,;\r\n\t",pos)) { GUID g; if(FAILED(CLSIDFromString(part,&g))) return CString(L"Enter valid GUIDs in major type and subtype pairs."); parsed.push_back(g); } if(parsed.size()%2) return CString(L"Enter one subtype for each major type."); f->guids=std::move(parsed); return CString(); });
 }
 c.group = L"Filter priority";
 struct Priority { const wchar_t* key; const wchar_t* label; const GUID* subtype; bool network; };
 const Priority priorities[] = {
  {L"http",L"HTTP",nullptr,true}, {L"udp",L"UDP",nullptr,true}, {L"avi",L"AVI",&MEDIASUBTYPE_Avi,false},
  {L"mkv",L"Matroska",&MEDIASUBTYPE_Matroska,false}, {L"mpegts",L"MPEG transport stream",&MEDIASUBTYPE_MPEG2_TRANSPORT,false},
  {L"mpeg",L"MPEG",&MEDIASUBTYPE_MPEG2_PROGRAM,false}, {L"mp4",L"MP4",&MEDIASUBTYPE_MP4,false},
  {L"flv",L"FLV",&MEDIASUBTYPE_FLV,false}, {L"wmv",L"Windows Media",&MEDIASUBTYPE_Asf,false}
 };
 for (const auto& p : priorities) {
  Catalog::Labels labels={L"Default"}; std::vector<CLSID> ids={CLSID_NULL};
  for (const auto& f : s.m_ExternalFilters) {
   if (f->iLoadType==FilterOverride::BLOCK || f->fTemporary) continue;
   CString name;
   if (f->type==FilterOverride::REGISTERED) name=CFGFilterRegistry(f->dispname).GetName();
   else if (::PathFileExistsW(MakeFullPath(f->path))) name=f->name;
   if (name.IsEmpty()) continue;
   bool source=f->guids.empty(), match=source;
   for (auto it=f->guids.begin(); it!=f->guids.end();) {
    GUID major=*it++; if(it==f->guids.end()) break; GUID sub=*it++;
    if (!p.network && major==MEDIATYPE_Stream && (sub==MEDIASUBTYPE_NULL || sub==*p.subtype ||
        ((CString(p.key)==L"mpeg" || CString(p.key)==L"mpegts") && (sub==MEDIASUBTYPE_MPEG1System || sub==MEDIASUBTYPE_MPEG2_PROGRAM || sub==MEDIASUBTYPE_MPEG2_TRANSPORT || sub==MEDIASUBTYPE_MPEG2_PVA)))) match=true;
   }
   if ((p.network && !source) || !match) continue;
   labels.push_back(name); ids.push_back(f->clsid);
  }
  CString key=p.key; CLSID current=s.FiltersPriority.values[key]; int selected=0;
  for (size_t i=1;i<ids.size();++i) if (ids[i]==current) { selected=static_cast<int>(i); break; }
  if (selected==0 && current!=CLSID_NULL) { selected=static_cast<int>(ids.size()); ids.push_back(current); labels.push_back(L"Unavailable filter " + guidText(current)); }
  c.choice(CString(L"formats.priority.")+key,p.label,selected,0,labels,[&s,key,ids](int i) { if(i<0 || static_cast<size_t>(i)>=ids.size()) return CString(L"Invalid filter selection."); s.FiltersPriority.values[key]=ids[i]; return CString(); });
 }
}
