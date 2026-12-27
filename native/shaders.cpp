#include "stdafx.h"
#include "MainFrm.h"
#include "filters/renderer/VideoRenderers/PixelShaderCompiler.h"

// The GPUI window and graph share the MFC apartment. All strings passed back to
// Rust are copied synchronously, including compiler output of arbitrary length.
using ShaderText = void (*)(void*, const wchar_t*, size_t);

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

    static bool save(int dx, LPCWSTR name, LPCWSTR source, bool replace) {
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
        restore();
        return true;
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
