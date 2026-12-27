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

extern "C" int mpc_file_info(void* ctx, FileInfoField field, FileInfoResource resource)
{
    try { return CanopyFileInfo::collect(ctx, field, resource); }
    catch (...) { return 0; }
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
