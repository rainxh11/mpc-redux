#include "stdafx.h"
#include "MainFrm.h"
#include "DSUtil/FileHandle.h"
#include "DSUtil/HTTPAsync.h"
#include "DSUtil/ISOLang.h"
#include "filters/reader/CDDAReader/CDDAReader.h"
#include "filters/reader/CDXAReader/CDXAReader.h"
#include "filters/reader/VTSReader/VTSReader.h"
#include <clsids.h>
#include <moreuuids.h>
#include <atlbase.h>
#include <shobjidl.h>
#include <thread>

namespace {
enum Phase { Ready, Copying, Merging, Saved, Failed, Cancelled, Confirm, Finishing };
struct CopyStatus {
    const wchar_t* name;
    const wchar_t* destination;
    const wchar_t* message;
    uint64_t written, length;
    int phase, index, count, flags;
};

HRESULT lastError() {
    const DWORD code = GetLastError();
    return code ? HRESULT_FROM_WIN32(code) : E_FAIL;
}

struct Datagram {
    SOCKET socket = INVALID_SOCKET;
    ~Datagram() {
        if (socket != INVALID_SOCKET) closesocket(socket);
        WSACleanup();
    }
};

bool sameFile(const CStringW& source, const CStringW& destination) {
    if (source.CompareNoCase(destination) == 0) return true;
    if (PathIsURLW(source) || !PathFileExistsW(destination)) return false;
    auto identity = [](const CStringW& path, BY_HANDLE_FILE_INFORMATION& info) {
        HANDLE h = CreateFileW(path, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            nullptr, OPEN_EXISTING, 0, nullptr);
        if (h == INVALID_HANDLE_VALUE) return false;
        BOOL ok = GetFileInformationByHandle(h, &info);
        CloseHandle(h);
        return !!ok;
    };
    BY_HANDLE_FILE_INFORMATION a{}, b{};
    return identity(source, a) && identity(destination, b)
        && a.dwVolumeSerialNumber == b.dwVolumeSerialNumber
        && a.nFileIndexHigh == b.nFileIndexHigh && a.nFileIndexLow == b.nFileIndexLow;
}
}

struct CanopySaveCopy {
#include "canopy_save_plan.inc"

    // Only the STA touches the player. The worker has independent readers,
    // its own COM apartment and a frozen list of input and output paths.
    uintptr_t graph = 0;
    CStringW source, name, destination, message;
    std::vector<CStringW> outputs;
    bool paused = false, udp = false, merge = false, preferMerge = false, use3dyd = false;
    DWORD timeout = 0;
    int count = 1;
    std::thread worker;
    std::atomic<int> phase{Ready}, index{0};
    std::atomic<uint64_t> written{0}, length{0};
    std::atomic<bool> abort{false}, finish{false};

    static CMainFrame* player() {
        auto f = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
        return f && f->m_eMediaLoadState == MLS_LOADED && f->GetPlaybackMode() == PM_FILE
            && f->m_pGB && f->m_pMC ? f : nullptr;
    }
    bool current(CMainFrame* f) const {
        return f && uintptr_t(f->m_pGB.p) == graph && f->m_PlaybackInfo.RenderedPath == source;
    }
    void restore() {
        if (worker.joinable()) worker.join();
        if (paused) {
            paused = false;
            auto f = player();
            OAFilterState state;
            if (current(f) && SUCCEEDED(f->m_pMC->GetState(0, &state)) && state == State_Paused) f->Run();
        }
    }
    ~CanopySaveCopy() {
        abort = true;
        restore();
    }

    bool init() {
        auto f = player();
        if (!f) return false;
        graph = uintptr_t(f->m_pGB.p);
        source = f->m_PlaybackInfo.RenderedPath;
        if (source.IsEmpty()) return false;
        CUrlParser url(source.GetString());
        udp = CStringW(url.GetSchemeName()).CompareNoCase(L"udp") == 0;
        const CStringW host(url.GetHostName());
        // The private range service URL ends with a per-session secret.
        if (host == L"127.0.0.1" || host == L"[::1]" || host.CompareNoCase(L"localhost") == 0) {
            name = L"streaming_saved.ts";
        } else {
            name = suggested(f, source);
        }
        if (name.IsEmpty()) name = L"streaming_saved.ts";
        FixFilename(name);
        use3dyd = !!FindFilter(CLSID_3DYDYoutubeSource, f->m_pGB);
        auto& settings = AfxGetAppSettings();
        count = std::max(1, int(f->m_YtDlp.GetFilesCount()));
        if (count > 1) m_ffmpegPath = GetFullExePath(settings.strFFmpegExePath, true);
        preferMerge = settings.bFFmpegMerge && !m_ffmpegPath.IsEmpty();
        timeout = settings.iNetworkTimeout * 1000;
        return true;
    }

    void fail(const wchar_t* why) {
        message = why;
        phase = Failed;
    }

    void start(const wchar_t* path, bool combine, bool overwrite) {
        if (worker.joinable()) return;
        auto f = player();
        if (!current(f)) return fail(L"The playback source changed. Reopen Save a copy.");
        message.Empty();
        destination = path;
        if (destination.IsEmpty()) return fail(L"Select a destination file.");
        m_saveItems.clear();
        m_mergedFile.Empty();
        m_iSubLangDefault = -1;
        plan(source, destination, f->m_YtDlp);
        if (m_saveItems.empty()) return fail(L"No tracks are available to save.");
        auto& settings = AfxGetAppSettings();
        SetLangDefault("en");
        SetLangDefault(CStringA(settings.strYdlAudioLang));
        count = int(m_saveItems.size());
        merge = combine && !m_ffmpegPath.IsEmpty() && !m_mergedFile.IsEmpty();
        // The generated mapping quotes the title and passes the format as one argument.
        m_title.Replace(L'"', L'\'');
        m_title.Replace(L'\\', L'/');
        if (merge) {
            auto ext = GetFileExt(m_mergedFile).Mid(1);
            if (ext.IsEmpty() || ext.SpanIncluding(L"abcdefghijklmnopqrstuvwxyz0123456789") != ext)
                return fail(L"Choose a supported file extension for merging.");
        }
        outputs.clear();
        for (const auto& item : m_saveItems) {
            // Sidecar suffixes come from remote track metadata.
            if (item.lang.FindOneOf("\\/:*?\"<>|") >= 0 || item.ext.FindOneOf("\\/:*?\"<>|") >= 0)
                return fail(L"The stream supplied an invalid track name.");
            outputs.emplace_back(item.dstPath);
        }
        if (merge) destination = m_mergedFile;
        for (int i = 0; i < (merge ? 1 : count); ++i) {
            const auto& target = merge ? m_mergedFile : outputs[i];
            for (int j = 0; j < i; ++j) {
                if (!target.CompareNoCase(outputs[j])) return fail(L"Two tracks have the same destination name.");
            }
            if (sameFile(source, target)) return fail(L"Choose a destination different from the source file.");
            if (PathIsDirectoryW(target)) return fail(L"Choose a file instead of a folder.");
            if (!overwrite && target.CompareNoCase(path) && PathFileExistsW(target)) {
                message += target + L"\n";
            }
        }
        if (!message.IsEmpty()) {
            phase = Confirm;
            return;
        }
        if (!m_ffmpegPath.IsEmpty()) settings.bFFmpegMerge = combine;
        OAFilterState state;
        paused = SUCCEEDED(f->m_pMC->GetState(0, &state)) && state == State_Running;
        if (paused) f->Pause();
        abort = false;
        finish = false;
        written = 0;
        length = 0;
        index = 0;
        phase = Copying;
        worker = std::thread([this, overwrite, approved = CStringW(path)] {
            HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
            if (SUCCEEDED(hr)) {
                try { hr = transfer(approved, overwrite); }
                catch (CException* e) { e->Delete(); hr = E_FAIL; }
                catch (...) { hr = E_FAIL; }
                CoUninitialize();
            }
            if (SUCCEEDED(hr)) {
                phase = Saved;
            } else if (abort && phase != Finishing) {
                phase = Cancelled;
            } else {
                CStringW explanation;
                wchar_t reason[512] = {};
                FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, nullptr,
                    HRESULT_FACILITY(hr) == FACILITY_WIN32 ? HRESULT_CODE(hr) : DWORD(hr),
                    0, reason, _countof(reason), nullptr);
                explanation.Format(L"%s (0x%08X). %s", phase == Merging ? L"FFmpeg could not merge the tracks" :
                    phase == Finishing ? L"Could not move the completed copy into place" : L"Could not save the file",
                    unsigned(hr), reason);
                fail(explanation.Trim());
            }
        });
    }

    static DWORD CALLBACK progress(LARGE_INTEGER total, LARGE_INTEGER done, LARGE_INTEGER,
        LARGE_INTEGER, DWORD, DWORD, HANDLE, HANDLE, LPVOID context) {
        auto job = static_cast<CanopySaveCopy*>(context);
        job->length = total.QuadPart;
        job->written = done.QuadPart;
        return job->abort ? PROGRESS_CANCEL : PROGRESS_CONTINUE;
    }

    // Read the same IAsyncReader output that StreamDriveThru consumes, so a
    // failed read or short write is reported instead of waiting forever for EOS.
    template<class Reader>
    static CComPtr<IBaseFilter> disc(const CStringW& path) {
        HRESULT hr = S_OK;
        CComPtr<IUnknown> unknown = (IUnknown*)(INonDelegatingUnknown*)DNew Reader(nullptr, &hr);
        CComQIPtr<IFileSourceFilter> reader = unknown.p;
        if (FAILED(hr) || !reader || FAILED(reader->Load(path, nullptr))) return {};
        return CComQIPtr<IBaseFilter>(unknown.p);
    }

    template<class Read>
    HRESULT stream(const CStringW& path, Read read) {
        HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (h == INVALID_HANDLE_VALUE) return lastError();
        ATL::CHandle file(h);
        std::vector<BYTE> buffer(65536);
        while (!abort && !finish) {
            DWORD n = 0;
            HRESULT hr = read(buffer.data(), DWORD(buffer.size()), n);
            if (FAILED(hr)) return hr;
            if (!n) break;
            DWORD done = 0;
            if (!WriteFile(h, buffer.data(), n, &done, nullptr)) return lastError();
            if (done != n) return HRESULT_FROM_WIN32(ERROR_DISK_FULL);
            written += n;
            if (length && written == length.load()) break;
        }
        if (abort) return E_ABORT;
        if (!written || (length && written != length.load())) return HRESULT_FROM_WIN32(ERROR_HANDLE_EOF);
        return FlushFileBuffers(h) ? S_OK : lastError();
    }

    HRESULT receive(const SaveItem_t& item) {
        WSADATA data{};
        int result = WSAStartup(MAKEWORD(2, 2), &data);
        if (result) return HRESULT_FROM_WIN32(result);
        Datagram d;
        CUrlParser url(item.path.GetString());
        ip_mreq group{};
        if (InetPton(AF_INET, url.GetHostName(), &group.imr_multiaddr) != 1) return E_INVALIDARG;
        sockaddr_in addr{};
        addr.sin_family = AF_INET;
        addr.sin_port = htons((u_short)url.GetPortNumber());
        d.socket = socket(AF_INET, SOCK_DGRAM, 0);
        DWORD opt = 1;
        if (d.socket == INVALID_SOCKET ||
            setsockopt(d.socket, SOL_SOCKET, SO_REUSEADDR, (const char*)&opt, sizeof(opt)) ||
            bind(d.socket, (sockaddr*)&addr, sizeof(addr)) ||
            (IN_MULTICAST(ntohl(group.imr_multiaddr.s_addr)) &&
                setsockopt(d.socket, IPPROTO_IP, IP_ADD_MEMBERSHIP, (const char*)&group, sizeof(group))))
            return HRESULT_FROM_WIN32(WSAGetLastError());
        opt = 200;
        if (setsockopt(d.socket, SOL_SOCKET, SO_RCVTIMEO, (const char*)&opt, sizeof(opt)))
            return HRESULT_FROM_WIN32(WSAGetLastError());
        return stream(item.dstPath, [&](BYTE* buffer, DWORD size, DWORD& n) -> HRESULT {
            for (int i = 0; i < 21 && !abort && !finish; ++i) {
                int bytes = recv(d.socket, (char*)buffer, int(size), 0);
                if (bytes > 0) { n = DWORD(bytes); return S_OK; }
                if (bytes < 0 && WSAGetLastError() != WSAETIMEDOUT) return HRESULT_FROM_WIN32(WSAGetLastError());
            }
            return written ? S_FALSE : HRESULT_FROM_WIN32(ERROR_TIMEOUT);
        });
    }

    HRESULT copyItem(const SaveItem_t& item) {
        if (udp) return receive(item);
        CComPtr<IBaseFilter> filter;
        CComPtr<IGraphBuilder> graphForReader;
        if (PathIsURLW(item.path)) {
            if (use3dyd && SUCCEEDED(graphForReader.CoCreateInstance(CLSID_FilterGraph))
                    && SUCCEEDED(filter.CoCreateInstance(CLSID_3DYDYoutubeSource))) {
                CComQIPtr<IFileSourceFilter> reader = filter.p;
                if (!reader || FAILED(graphForReader->AddFilter(filter, L"Stream reader"))
                        || FAILED(reader->Load(item.path, nullptr))) filter.Release();
            }
            if (!filter) {
                CUrlParser url(item.path.GetString());
                if (url.GetScheme() != INTERNET_SCHEME_HTTP && url.GetScheme() != INTERNET_SCHEME_HTTPS)
                    return HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED);
                CHTTPAsync client;
                HRESULT hr = client.Connect(item.path, timeout);
                if (FAILED(hr)) return hr;
                length = client.GetLenght();
                return stream(item.dstPath, [&](BYTE* buffer, DWORD size, DWORD& n) {
                    return client.Read(buffer, size, n, http::readTimeout);
                });
            }
        } else {
            filter = disc<CCDDAReader>(item.path);
            if (!filter) filter = disc<CCDXAReader>(item.path);
            if (!filter) filter = disc<CVTSReader>(item.path);
            if (!filter) {
                return CopyFileExW(item.path, item.dstPath, progress, this, nullptr, COPY_FILE_FAIL_IF_EXISTS)
                    ? S_OK : lastError();
            }
        }
        CComQIPtr<IAsyncReader> reader = GetFirstPin(filter, PINDIR_OUTPUT);
        if (!reader) return E_NOINTERFACE;
        LONGLONG total = 0, available = 0;
        HRESULT hr = reader->Length(&total, &available);
        if (FAILED(hr) || total <= 0) return E_FAIL;
        length = total;
        return stream(item.dstPath, [&](BYTE* buffer, DWORD size, DWORD& n) -> HRESULT {
            n = DWORD(std::min<uint64_t>(size, length.load() - written.load()));
            HRESULT result = reader->SyncRead(written.load(), n, buffer);
            return result == S_OK ? S_OK : HRESULT_FROM_WIN32(ERROR_READ_FAULT);
        });
    }

    HRESULT runMerge(const CStringW& temp) {
        phase = Merging;
        CStringW command = L"\"" + m_ffmpegPath + L"\" " + arguments(temp);
        STARTUPINFOW startup{sizeof(STARTUPINFOW)};
        PROCESS_INFORMATION process{};
        BOOL started = CreateProcessW(m_ffmpegPath, command.GetBuffer(), nullptr, nullptr, FALSE,
            CREATE_NO_WINDOW, nullptr, nullptr, &startup, &process);
        DWORD error = GetLastError();
        command.ReleaseBuffer();
        if (!started) return HRESULT_FROM_WIN32(error);
        CloseHandle(process.hThread);
        ATL::CHandle handle(process.hProcess);
        while (WaitForSingleObject(process.hProcess, 100) == WAIT_TIMEOUT) {
            if (abort) {
                TerminateProcess(process.hProcess, ERROR_CANCELLED);
                WaitForSingleObject(process.hProcess, INFINITE);
                return E_ABORT;
            }
        }
        DWORD code = 0;
        if (!GetExitCodeProcess(process.hProcess, &code) || code != 0) return E_FAIL;
        WIN32_FILE_ATTRIBUTE_DATA attr{};
        return GetFileAttributesExW(temp, GetFileExInfoStandard, &attr)
            && (attr.nFileSizeHigh || attr.nFileSizeLow) ? S_OK : E_FAIL;
    }

    HRESULT transfer(const CStringW& approved, bool overwrite) {
        // Never write into an existing destination while a transfer can still
        // fail or be cancelled. Private scratch paths are on the same volume.
        GUID id{};
        if (FAILED(CoCreateGuid(&id))) return E_FAIL;
        CStringW folder = GetCombineFilePath(GetFolderPath(approved), L".mpc-" + CStringFromGUID(id));
        if (!CreateDirectoryW(folder, nullptr)) return lastError();
        struct Scratch {
            CStringW folder;
            std::vector<CStringW> paths;
            ~Scratch() {
                for (const auto& path : paths) {
                    SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
                    DeleteFileW(path);
                }
                RemoveDirectoryW(folder);
            }
        } scratch{folder, {}};
        for (int i = 0; i < count; ++i) {
            if (abort) return E_ABORT;
            index = i;
            length = 0;
            written = 0;
            auto& item = m_saveItems[i];
            CStringW leaf;
            leaf.Format(L"%d", i);
            item.dstPath = GetCombineFilePath(folder, leaf + GetFileExt(outputs[i]));
            scratch.paths.push_back(item.dstPath);
            HRESULT hr = copyItem(item);
            if (FAILED(hr)) return hr;
        }
        if (abort) return E_ABORT;
        if (merge) {
            scratch.paths.push_back(GetCombineFilePath(folder, L"merged.tmp"));
            HRESULT hr = runMerge(scratch.paths.back());
            if (FAILED(hr)) return hr;
        }
        phase = Finishing;
        if (abort) { phase = Cancelled; return E_ABORT; }
        // Publish the primary file last. If any sidecar fails, restore the
        // preceding files from same-volume backups in the staging directory.
        std::vector<CStringW> backups(count);
        for (int i = merge ? 0 : count - 1; i >= 0; --i) {
            const auto& target = merge ? m_mergedFile : outputs[i];
            const auto& temp = merge ? scratch.paths.back() : scratch.paths[i];
            BOOL published;
            if ((overwrite || !target.CompareNoCase(approved)) && PathFileExistsW(target)) {
                CStringW leaf;
                leaf.Format(L"old-%d", i);
                backups[i] = GetCombineFilePath(folder, leaf);
                published = ReplaceFileW(target, temp, backups[i], 0, nullptr, nullptr);
            } else {
                published = MoveFileExW(temp, target, MOVEFILE_WRITE_THROUGH);
            }
            if (!published) {
                const HRESULT failure = lastError();
                if (!backups[i].IsEmpty() && !PathFileExistsW(target))
                    MoveFileW(backups[i], target);
                for (int j = i + 1; !merge && j < count; ++j) {
                    if (backups[j].IsEmpty()) MoveFileW(outputs[j], scratch.paths[j]);
                    else MoveFileExW(backups[j], outputs[j], MOVEFILE_REPLACE_EXISTING);
                }
                // Never delete a backup if restoring it failed.
                return failure;
            }
        }
        for (const auto& backup : backups) {
            if (!backup.IsEmpty()) DeleteFileW(backup);
        }
        return S_OK;
    }
};

extern "C" CanopySaveCopy* mpc_copy_create() {
    try {
        auto job = std::make_unique<CanopySaveCopy>();
        if (job->init()) return job.release();
    } catch (...) {}
    return nullptr;
}
extern "C" void mpc_copy_free(CanopySaveCopy* job) { delete job; }
extern "C" void mpc_copy_stop(CanopySaveCopy* job, int keep) {
    if (keep && job->udp) job->finish = true;
    else job->abort = true;
}
extern "C" void mpc_copy_start(CanopySaveCopy* job, const wchar_t* path, int merge, int overwrite) {
    try { job->start(path, !!merge, !!overwrite); }
    catch (...) { job->restore(); job->fail(L"Could not start the file transfer."); }
}
extern "C" void mpc_copy_status(CanopySaveCopy* job, CopyStatus* out) {
    const int state = job->phase.load();
    const bool done = state == Saved || state == Failed || state == Cancelled;
    if (done) job->restore();
    const int i = job->index.load();
    const auto& path = state == Copying && size_t(i) < job->outputs.size() ? job->outputs[i] : job->destination;
    *out = {job->name.GetString(), path.GetString(),
        (state == Failed || state == Confirm) ? job->message.GetString() : L"",
        job->written.load(), job->length.load(), state, i, job->count,
        (job->preferMerge ? 1 : 0) | (!job->m_ffmpegPath.IsEmpty() ? 2 : 0) | (job->udp ? 4 : 0)};
}

// This runs on a separate STA. It has no pointer to the job, player or GPUI view.
extern "C" int mpc_copy_pick(HWND owner, const wchar_t* name, int tracks,
        void* context, void (*visit)(void*, const wchar_t*)) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return -1;
    struct Apartment { ~Apartment() { CoUninitialize(); } } apartment;
    try {
        CComPtr<IFileSaveDialog> dialog;
        if (!IsWindow(owner) || FAILED(dialog.CoCreateInstance(CLSID_FileSaveDialog))) return -1;
        CStringW ext = GetFileExt(name).Mid(1);
        CStringW pattern = L"*." + ext;
        CStringW label = L"Media (" + pattern + L")";
        COMDLG_FILTERSPEC types[] = {{label.GetString(), pattern.GetString()}, {L"All files", L"*.*"}};
        if (!ext.IsEmpty()) {
            dialog->SetFileTypes(tracks > 1 ? 1 : 2, types);
            dialog->SetDefaultExtension(ext);
        }
        dialog->SetTitle(L"Save a copy");
        dialog->SetFileName(name);
        FILEOPENDIALOGOPTIONS options{};
        if (FAILED(dialog->GetOptions(&options)) || FAILED(dialog->SetOptions(options | FOS_FORCEFILESYSTEM
                | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR))) return -1;
        HRESULT hr = dialog->Show(owner);
        if (hr == HRESULT_FROM_WIN32(ERROR_CANCELLED)) return 0;
        CComPtr<IShellItem> item;
        CComHeapPtr<wchar_t> path;
        if (FAILED(hr) || FAILED(dialog->GetResult(&item)) || FAILED(item->GetDisplayName(SIGDN_FILESYSPATH, &path)))
            return -1;
        visit(context, path);
        return 1;
    } catch (...) { return -1; }
}
