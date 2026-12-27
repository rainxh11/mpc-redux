#include "stdafx.h"
#include "MainFrm.h"
#include "filters/renderer/VideoRenderers/PixelShaderCompiler.h"

// The GPUI window and graph share the MFC apartment. All strings passed back to
// Rust are copied synchronously, including compiler output of arbitrary length.
using ShaderText = void (*)(void*, const wchar_t*, size_t);

// A null source refers to a shader in the native profile. Bundled defaults
// can be previewed without creating files in the user's profile.
struct ShaderEntry {
    int stage; // DX9 pre-resize, DX9 post-resize, DX11 post-resize
    LPCWSTR label;
    LPCWSTR source;
};

struct CanopyShaders {
    static CMainFrame* frame() {
        auto wnd = AfxGetMainWnd();
        return wnd && IsWindow(wnd->GetSafeHwnd()) ? DYNAMIC_DOWNCAST(CMainFrame, wnd) : nullptr;
    }

    static CString folder(int dx) {
        CString path;
        if (!AfxGetMyApp()->GetAppSavePath(path)) return {};
        return path + (dx == 11 ? L"Shaders11\\" : L"Shaders\\");
    }

    static int mode() {
        auto f = frame();
        if (f && f->m_eMediaLoadState == MLS_LOADED && f->m_pCAP) {
            int mode = f->m_pCAP->GetPixelShaderMode();
            if (mode == 9 || mode == 11) return mode;
        }
        return AfxGetAppSettings().m_VRSettings.iVideoRenderer == VIDRNDT_MPCVR && IsWindows8OrGreater() ? 11 : 9;
    }

    static void restore() {
        auto f = frame();
        if (f && f->m_eMediaLoadState == MLS_LOADED && f->m_pCAP) {
            f->SetShaders();
            if (f->GetMediaState() != State_Running) f->m_pCAP->Paint(false);
        }
    }

    static bool read(int dx, LPCWSTR name, CString& output) {
        auto f = frame();
        if (!f) return false;
        if (auto shader = f->GetShader(name, dx == 11)) {
            output = shader->srcdata;
            return true;
        }
        return false;
    }

    static bool remove(int dx, LPCWSTR name) {
        auto f = frame();
        const auto dir = folder(dx);
        if (!f || dir.IsEmpty() || !name || !*name || wcspbrk(name, L"\\/:|<>\"?*\r\n"))
            return false;
        // DeleteShaderFile returns true only when it also evicts a cache entry.
        // A just-saved shader may not have been loaded into that cache yet.
        const CString path = dir + name + L".hlsl";
        if (!f->DeleteShaderFile(name, dx == 11) && PathFileExistsW(path)) return false;
        restore();
        return true;
    }

    static bool save(int dx, LPCWSTR name, LPCWSTR source, bool replace, bool refresh = true) {
        auto f = frame();
        CString path = folder(dx);
        if (!f || path.IsEmpty()) return false;
        if (!PathIsDirectoryW(path) && SHCreateDirectoryExW(nullptr, path, nullptr) != ERROR_SUCCESS)
            return false;
        // SaveShaderFile truncates an existing file. Give it a private sibling
        // and replace the destination only after the native writer succeeds.
        ShaderC shader;
        shader.label.Format(L".redux-%lu-%llu", GetCurrentProcessId(), GetTickCount64());
        shader.profile = dx == 11 ? L"ps_4_0" : L"ps_3_0";
        shader.srcdata = source;
        shader.srcdata.Remove(L'\r');
        const CString temporary = path + shader.label + L".hlsl";
        const CString destination = path + name + L".hlsl";
        HANDLE h = CreateFileW(temporary, GENERIC_WRITE, 0, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (h == INVALID_HANDLE_VALUE) return false;
        CloseHandle(h);
        bool saved = false;
        try {
            saved = f->SaveShaderFile(&shader, dx == 11)
                && MoveFileExW(temporary, destination,
                    MOVEFILE_WRITE_THROUGH | (replace ? MOVEFILE_REPLACE_EXISTING : 0));
        } catch (...) {
            DeleteFileW(temporary);
            throw;
        }
        if (!saved) {
            DeleteFileW(temporary);
            return false;
        }
        f->m_ShaderCashe.remove_if([=](const ShaderC& s) { return s.Match(name, dx == 11); });
        if (refresh) restore();
        return true;
    }

    static int renderer(CMainFrame* f) {
        if (!f || f->m_eMediaLoadState != MLS_LOADED || !f->m_pCAP) return 0;
        const int dx = f->m_pCAP->GetPixelShaderMode();
        return dx == 9 || dx == 11 ? dx : 0;
    }

    static CString labels(const std::list<CString>& list) {
        CString result;
        for (const auto& label : list) result += label + L"|";
        return result;
    }

    static int snapshot(void* context, ShaderText receive) {
        auto f = frame();
        if (!f) return -1;
        auto& s = AfxGetAppSettings();
        const auto data = labels(s.ShaderList) + L"\n" + labels(s.ShaderListScreenSpace)
            + L"\n" + labels(s.Shaders11PostScale);
        receive(context, data.GetString(), data.GetLength());
        const bool dx11 = (s.m_VRSettings.iVideoRenderer == VIDRNDT_MPCVR && IsWindows7SP1OrGreater())
            || renderer(f) == 11;
        return (f->m_bToggleShader ? 1 : 0) | (f->m_bToggleShaderScreenSpace ? 2 : 0)
            | (dx11 ? 4 : 0) | (mode() == 11 ? 8 : 0) | (renderer(f) << 8);
    }

    static bool write(const std::list<CString>& pre, const std::list<CString>& post,
                      const std::list<CString>& post11, bool before, bool after) {
        auto& profile = AfxGetProfile();
        return profile.WriteString(IDS_R_SETTINGS, IDS_RS_SHADERLIST, labels(pre))
            && profile.WriteString(IDS_R_SETTINGS, IDS_RS_SHADERLISTSCREENSPACE, labels(post))
            && profile.WriteString(IDS_R_SETTINGS, IDS_RS_SHADERS11POSTSCALE, labels(post11))
            && profile.WriteBool(IDS_R_SETTINGS, IDS_RS_TOGGLESHADER, before)
            && profile.WriteBool(IDS_R_SETTINGS, IDS_RS_TOGGLESHADERSSCREENSPACE, after);
    }

    // Keep drafts out of CAppSettings. Otherwise a settings save or closing the
    // player while this modeless dialog is open would serialize a preview.
    static int chains(const ShaderEntry* items, size_t count, int flags, bool commit, CString& error) {
        auto f = frame();
        if (!f) return -1;
        const int dx = renderer(f);
        const bool before = !!(flags & 1), after = !!(flags & 2);
        std::list<CString> lists[3];
        if (dx) {
            if (dx == 9) f->m_pCAP->ClearPixelShaders(TARGET_FRAME);
            f->m_pCAP->ClearPixelShaders(TARGET_SCREEN);
        }
        for (size_t i = 0; i < count; ++i) {
            const auto& item = items[i];
            if (item.stage < 0 || item.stage > 2 || !item.label || !*item.label ||
                wcspbrk(item.label, L"\\/:|<>\"?*\r\n")) {
                error = L"Invalid shader name in the chain.";
                return -1;
            }
            lists[item.stage].emplace_back(item.label);
            if (!dx || (item.stage == 2) != (dx == 11) || !(item.stage == 0 ? before : after))
                continue;
            CString source;
            if (item.source) source = item.source;
            else if (!read(dx, item.label, source)) {
                error.Format(L"Could not load %s.hlsl.", item.label);
                return -1;
            }
            const HRESULT hr = f->m_pCAP->AddPixelShader(item.stage == 0 ? TARGET_FRAME : TARGET_SCREEN,
                item.label, dx == 11 ? "ps_4_0" : "ps_3_0", CStringA(source));
            if (hr != S_OK) {
                error.Format(L"Could not apply %s (0x%08X).", item.label, hr);
                return -1;
            }
        }
        if (commit) {
            // SetShaders resolves names through GetShader on future graphs.
            // Install only selected stock shaders, without overwriting user edits.
            for (size_t i = 0; i < count; ++i) {
                const auto& item = items[i];
                if (!item.source) continue;
                const int version = item.stage == 2 ? 11 : 9;
                const CString path = folder(version) + item.label + L".hlsl";
                if (!PathFileExistsW(path) && !save(version, item.label, item.source, false, false)) {
                    error.Format(L"Could not install %s.hlsl in the shader folder.", item.label);
                    return -1;
                }
            }
            auto& s = AfxGetAppSettings();
            if (!write(lists[0], lists[1], lists[2], before, after)) {
                write(s.ShaderList, s.ShaderListScreenSpace, s.Shaders11PostScale,
                      f->m_bToggleShader, f->m_bToggleShaderScreenSpace);
                error = L"Could not save the shader settings.";
                return -1;
            }
            s.ShaderList.swap(lists[0]);
            s.ShaderListScreenSpace.swap(lists[1]);
            s.Shaders11PostScale.swap(lists[2]);
            s.bToggleShader = f->m_bToggleShader = before;
            s.bToggleShaderScreenSpace = f->m_bToggleShaderScreenSpace = after;
            AfxGetProfile().Flush(false);
        }
        if (dx && f->GetMediaState() != State_Running) f->m_pCAP->Paint(false);
        return dx;
    }

    static int preview(int dx, LPCWSTR label, LPCWSTR source, CString& output) {
        restore();
        CPixelShaderCompiler compiler(nullptr, true);
        CStringA code(source), profile(dx == 11 ? "ps_4_0" : "ps_3_0");
        CString assembly;
        auto hr = compiler.CompileShader(code, "main", profile, D3DCOMPILE_DEBUG,
                                         nullptr, nullptr, &output, &assembly);
        if (FAILED(hr)) {
            if (output.IsEmpty()) output.Format(L"Shader compiler unavailable (0x%08X).", hr);
            return -1;
        }
        auto f = frame();
        int result = 0;
        if (!f || f->m_eMediaLoadState != MLS_LOADED || !f->m_pCAP) {
            output = L"Compiled. Open a video with a compatible renderer to preview.";
        } else if (f->m_pCAP->GetPixelShaderMode() != dx) {
            output.Format(L"Compiled. The active renderer does not support DX%d shader previews.", dx);
        } else {
            hr = f->m_pCAP->AddPixelShader(TARGET_SCREEN, label, profile, code);
            if (hr == S_OK) {
                if (f->GetMediaState() != State_Running) f->m_pCAP->Paint(false);
                output = L"Compiled. Preview active on the player.";
                result = 1;
            } else {
                output.Format(L"Compiled. The renderer rejected the preview (0x%08X).", hr);
                result = -1;
            }
        }
        output += L"\n\n";
        output += assembly;
        return result;
    }
};

extern "C" int mpc_shader_mode() {
    return CanopyShaders::mode();
}

extern "C" int mpc_shader_chains(int op, const ShaderEntry* items, size_t count, int flags,
                                 void* context, ShaderText receive) {
    CString error;
    try {
        if (op == 0) return CanopyShaders::snapshot(context, receive);
        const int status = CanopyShaders::chains(items, count, flags, op == 2, error);
        if (status >= 0) return status;
    } catch (CException* exception) {
        exception->Delete();
    } catch (...) {}
    if (op != 0) CanopyShaders::restore();
    if (error.IsEmpty()) error = L"Could not update the shader chains.";
    receive(context, error.GetString(), error.GetLength());
    return -1;
}

// Operations correspond to the Rust ShaderOp enum.
extern "C" int mpc_shader(int op, int dx, LPCWSTR name, LPCWSTR source,
                          void* context, ShaderText receive) {
    CString output;
    int result = 0;
    try {
        switch (op) {
        case 0: output = CanopyShaders::folder(dx); break;
        case 1:
            if (!CanopyShaders::read(dx, name, output)) {
                output = L"Cannot read the selected shader.";
                result = -1;
            }
            break;
        case 2: result = CanopyShaders::preview(dx, name, source, output); break;
        case 3:
        case 4:
            if (!CanopyShaders::save(dx, name, source, op == 3)) {
                output = L"Cannot save shader. Check the name, folder permissions and existing files.";
                result = -1;
            }
            break;
        case 5: CanopyShaders::restore(); break;
        case 6: {
            CStringA code;
            if (LoadResource(dx == 11 ? IDF_SHADER11_EMPTY : IDF_SHADER_EMPTY, code, L"FILE")) {
                output = CString(code);
            } else {
                output = L"Cannot load the shader template.";
                result = -1;
            }
            break;
        }
        case 7:
            if (!CanopyShaders::remove(dx, name)) {
                output = L"Could not delete the shader file. Check folder permissions.";
                result = -1;
            }
            break;
        default: return -1;
        }
    } catch (CException* error) {
        wchar_t message[512] = {};
        error->GetErrorMessage(message, _countof(message));
        error->Delete();
        output = message;
        result = -1;
    } catch (...) {
        output = L"Shader operation failed.";
        result = -1;
    }
    receive(context, output.GetString(), wcslen(output.GetString()));
    return result;
}
