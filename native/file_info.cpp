#include "stdafx.h"
#include "MainFrm.h"
#include "Misc.h"
#include "PPageFileInfoDetails.h"
#include "PPageFileInfoClip.h"
#include "PPageFileInfoRes.h"
#include <MediaInfo/MediaInfo.h>
#include <shlwapi.h>
#include <string>
#include <vector>

using FileInfoField = void (*)(void*, int, const wchar_t*, const wchar_t*);
using FileInfoResource = void (*)(void*, const wchar_t*, const wchar_t*, const wchar_t*, const unsigned char*, size_t);

// MediaInfo must never open a URL, network share, directory, or device. This helper
// only uses Win32 and standard-library types, including when called on its worker.
static bool local_file(const wchar_t* path)
{
    if (!path || !*path || PathIsURLW(path) || PathIsUNCW(path)) return false;
    if (wcsncmp(path, L"\\\\", 2) == 0 || wcsncmp(path, L"\\??\\", 4) == 0) return false;
    const DWORD needed = GetFullPathNameW(path, 0, nullptr, nullptr);
    if (!needed) return false;
    std::vector<wchar_t> full(needed + 1);
    const DWORD length = GetFullPathNameW(path, static_cast<DWORD>(full.size()), full.data(), nullptr);
    if (!length || length >= full.size() || PathIsUNCW(full.data())) return false;
    wchar_t root[MAX_PATH] = {};
    if (!GetVolumePathNameW(full.data(), root, _countof(root))) return false;
    const UINT drive = GetDriveTypeW(root);
    if (drive != DRIVE_FIXED && drive != DRIVE_REMOVABLE && drive != DRIVE_CDROM && drive != DRIVE_RAMDISK) return false;
    const DWORD attributes = GetFileAttributesW(full.data());
    return attributes != INVALID_FILE_ATTRIBUTES && !(attributes & FILE_ATTRIBUTE_DIRECTORY);
}

struct CanopyFileInfo {
    static UINT online(void* ctx, FileInfoField field) {
        auto* frame = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
        if (!frame || frame->GetLoadState() != MLS_LOADED || frame->GetPlaybackMode() != PM_FILE) return 0;
        const auto& yt = frame->m_YtDlp;
        const auto* video = yt.GetVFormat();
        if (!video) return 0;
        field(ctx, 0, L"Title", yt.mTitle);
        field(ctx, 1, L"Author", yt.mAuthor);
        field(ctx, 2, L"Description", yt.mDescription);
        field(ctx, 3, L"Format", video->desc);
        return yt.GetVideoFormatCount();
    }
    static void summary(void* ctx, void (*visit)(void*, const wchar_t*));
    static bool loopback(const CStringW& value) {
        CStringW lower(value);
        lower.MakeLower();
        return lower.Find(L"127.0.0.1") >= 0 || lower.Find(L"localhost") >= 0
            || lower.Find(L"[::1]") >= 0;
    }
    static void emit(void* ctx, FileInfoField field, int group, const wchar_t* label, const CStringW& value) {
        if (field && !value.IsEmpty() && (group == 3 || !loopback(value)))
            field(ctx, group, label, value.GetString());
    }
    static int collect(void* ctx, FileInfoField field, FileInfoResource resource) {
        CWnd* wnd = AfxGetMainWnd();
        CMainFrame* frame = wnd && ::IsWindow(wnd->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, wnd) : nullptr;
        if (!frame || frame->m_eMediaLoadState != MLS_LOADED || !frame->m_pGB) return 0;
        if (frame->GetPlaybackMode() != PM_FILE && frame->GetPlaybackMode() != PM_DVD) return 0;

        // Same source ordering as CMainFrame::OnFileProperties.
        std::list<CStringW> files;
        if (frame->GetPlaybackMode() == PM_FILE) {
            if (frame->m_YtDlp.GetFormatsCount()) {
                files.emplace_back(frame->m_wndPlaylistBar.GetCurFileName());
            } else {
                BeginEnumFilters(frame->m_pGB, pEF, pBF) {
                    if (CComQIPtr<IFileSourceFilter> source = pBF.p) {
                        LPOLESTR path = nullptr;
                        if (SUCCEEDED(source->GetCurFile(&path, nullptr)) && path && *path)
                            files.emplace_front(path);
                        CoTaskMemFree(path);
                    }
                }
                EndEnumFilters;
                if (files.empty()) files.emplace_back(frame->m_PlaybackInfo.RenderedPath);
            }
        } else {
            files.emplace_back(frame->GetCurDVDPath(TRUE));
        }
        if (files.empty() || files.front().IsEmpty()) return 0;
        const CStringW source(files.front());
        emit(ctx, field, 3, L"", source);
        for (const auto& path : files)
            if (local_file(path.GetString())) emit(ctx, field, 2, L"", path);

        // Construction gathers metadata, with no window creation or OnInitDialog.
        CPPageFileInfoDetails details(source, frame->m_pGB, frame->m_pCAP, frame->m_pDVDI);
        CPPageFileInfoClip clip(source, frame->m_pGB);
        CPPageFileInfoRes resources(source, frame->m_pGB, nullptr);
        CStringW type;
        if (!LoadType(source, type)) type = ResStr(IDS_AG_NOT_KNOWN);
        emit(ctx, field, 0, L"Type", type);
        emit(ctx, field, 0, L"Size", details.m_size);
        emit(ctx, field, 0, L"Duration", details.m_time);
        emit(ctx, field, 0, L"Resolution", details.m_resolution);
        emit(ctx, field, 0, L"Created", details.m_created);
        emit(ctx, field, 0, L"Encoding", details.m_encodingText);

        // The upstream page performs these overrides in OnInitDialog.
        const auto& yt = frame->m_YtDlp;
        if (!yt.mTitle.IsEmpty()) clip.m_clip = yt.mTitle;
        if (!yt.mAuthor.IsEmpty()) clip.m_author = yt.mAuthor;
        if (yt.mTime.wYear) {
            if (!yt.mTime.wHour && !yt.mTime.wMinute && !yt.mTime.wSecond)
                clip.m_descText.Format(ResStr(IDS_PUBLISHED) + L"%04hu-%02hu-%02hu\r\n\r\n", yt.mTime.wYear, yt.mTime.wMonth, yt.mTime.wDay);
            else
                clip.m_descText.Format(ResStr(IDS_PUBLISHED) + L"%04hu-%02hu-%02hu %02hu:%02hu:%02hu\r\n\r\n", yt.mTime.wYear, yt.mTime.wMonth, yt.mTime.wDay, yt.mTime.wHour, yt.mTime.wMinute, yt.mTime.wSecond);
        }
        if (!yt.mDescription.IsEmpty()) clip.m_descText.Append(yt.mDescription);
        emit(ctx, field, 1, L"Title", clip.m_clip);
        emit(ctx, field, 1, L"Author", clip.m_author);
        emit(ctx, field, 1, L"Album", clip.m_album);
        emit(ctx, field, 1, L"Copyright", clip.m_copyright);
        emit(ctx, field, 1, L"Rating", clip.m_rating);
        emit(ctx, field, 1, L"Description", clip.m_descText);
        if (resource) {
            for (const auto& item : resources.m_resources) {
                // Resource data remains owned by the page during this callback.
                const wchar_t* name = loopback(item.name) ? L"" : item.name.GetString();
                const wchar_t* desc = loopback(item.desc) ? L"" : item.desc.GetString();
                const wchar_t* mime = loopback(item.mime) ? L"" : item.mime.GetString();
                resource(ctx, name, desc, mime, item.data.data(), item.data.size());
            }
        }
        return 1;
    }
};

extern "C" UINT mpc_online_video(void* ctx, FileInfoField field) {
    return CanopyFileInfo::online(ctx, field);
}

extern "C" int mpc_file_info(void* ctx, FileInfoField field, FileInfoResource resource)
{
    try { return CanopyFileInfo::collect(ctx, field, resource); }
    catch (...) { return 0; }
}

// Read only connected pin types already held by the playback graph.
void CanopyFileInfo::summary(void* ctx, void (*visit)(void*, const wchar_t*))
{
    if (!visit) return;
    try {
        CWnd* wnd = AfxGetMainWnd();
        auto* frame = wnd ? DYNAMIC_DOWNCAST(CMainFrame, wnd) : nullptr;
        if (!frame || frame->m_eMediaLoadState != MLS_LOADED || !frame->m_pGB) return;
        CStringW video, audio;
        unsigned channels = 0;
        CComPtr<IEnumFilters> filters;
        if (SUCCEEDED(frame->m_pGB->EnumFilters(&filters))) {
            CComPtr<IBaseFilter> filter;
            while (filters->Next(1, &filter, nullptr) == S_OK) {
                CComPtr<IEnumPins> pins;
                if (SUCCEEDED(filter->EnumPins(&pins))) {
                    CComPtr<IPin> pin;
                    while (pins->Next(1, &pin, nullptr) == S_OK) {
                        PIN_DIRECTION direction;
                        CMediaType mt;
                        if (SUCCEEDED(pin->QueryDirection(&direction)) && direction == PINDIR_OUTPUT
                            && SUCCEEDED(pin->ConnectionMediaType(&mt))) {
                            if (mt.majortype == MEDIATYPE_Video && video.IsEmpty()) {
                                // FOURCC media subtypes use the standard DirectShow GUID suffix.
                                static const GUID fourccBase = {0, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
                                GUID subtype = mt.subtype;
                                subtype.Data1 = 0;
                                if (subtype == fourccBase) {
                                    DWORD code = mt.subtype.Data1;
                                    if (code == mmioFOURCC('H','2','6','4') || code == mmioFOURCC('h','2','6','4') || code == mmioFOURCC('a','v','c','1') || code == mmioFOURCC('A','V','C','1')) video = L"H.264";
                                    else if (code == mmioFOURCC('H','E','V','C') || code == mmioFOURCC('h','e','v','1') || code == mmioFOURCC('h','v','c','1')) video = L"HEVC";
                                    else if (code == mmioFOURCC('V','P','9','0') || code == mmioFOURCC('v','p','0','9')) video = L"VP9";
                                    else if (code == mmioFOURCC('A','V','0','1') || code == mmioFOURCC('a','v','0','1')) video = L"AV1";
                                }
                            }
                            if (mt.majortype == MEDIATYPE_Audio && mt.formattype == FORMAT_WaveFormatEx
                                && mt.pbFormat && mt.cbFormat >= sizeof(WAVEFORMATEX)) {
                                const auto* wave = reinterpret_cast<const WAVEFORMATEX*>(mt.pbFormat);
                                if (!channels && wave->nChannels) channels = wave->nChannels;
                                if (audio.IsEmpty()) {
                                    switch (wave->wFormatTag) {
                                    case 0x0055: audio = L"MP3"; break;
                                    case 0x00ff: audio = L"AAC"; break;
                                    case 0x2000: audio = L"AC-3"; break;
                                    case 0x2001: audio = L"DTS"; break;
                                    case 0xf1ac: audio = L"FLAC"; break;
                                    }
                                    if (!audio.IsEmpty() && wave->nChannels) channels = wave->nChannels;
                                }
                            }
                        }
                        pin.Release();
                    }
                }
                filter.Release();
            }
        }
        CStringW result;
        const CSize size = frame->m_bAudioOnly ? CSize(0, 0) : frame->GetVideoSize();
        if (size.cx > 0 && size.cy > 0) result.Format(L"%d × %d", size.cx, size.cy);
        auto append = [&result](const CStringW& part) {
            if (!part.IsEmpty()) { if (!result.IsEmpty()) result += L"  ·  "; result += part; }
        };
        append(video);
        if (channels) { CStringW count; count.Format(L"%u ch", channels); if (!audio.IsEmpty()) audio += L" "; audio += count; }
        append(audio);
        if (!result.IsEmpty()) visit(ctx, result);
    } catch (CException* error) { error->Delete(); } catch (...) {}
}

extern "C" void mpc_menu_summary(void* ctx, void (*visit)(void*, const wchar_t*))
{
    CanopyFileInfo::summary(ctx, visit);
}

extern "C" int mpc_media_info(const wchar_t* path, void* ctx, void (*visit)(void*, const wchar_t*))
{
    if (!visit || !local_file(path)) return 0;
    try {
        MediaInfoLib::MediaInfo mi;
        mi.Option(L"ParseSpeed", L"0.5");
        mi.Option(L"LegacyStreamDisplay", L"1");
        mi.Option(L"Complete");
        if (!mi.Open(path)) return 0;
        const auto text = mi.Inform();
        mi.Close();
        if (text.empty() || text.rfind(L"Unable to load", 0) == 0) return 0;
        visit(ctx, text.c_str());
        return 1;
    } catch (...) { return 0; }
}
