#include "stdafx.h"
#include "mpcvr.h"
#include "DSUtil/DSUtil.h"
#include <clsids.h>

extern "C" const wchar_t* canopy_mpcvr_manifest();

namespace {
HRESULT renderer_factory() {
    CComPtr<IClassFactory> factory;
    return CoGetClassObject(CLSID_MPCVR, CLSCTX_INPROC_SERVER, nullptr, IID_PPV_ARGS(&factory));
}

struct RendererContext {
    HANDLE handle = INVALID_HANDLE_VALUE;

    RendererContext() {
        // A leftover registry entry after uninstall isn't a usable renderer.
        if (SUCCEEDED(renderer_factory())) return;
        ACTCTXW context = {sizeof(context)};
        context.lpSource = canopy_mpcvr_manifest();
        if (context.lpSource) handle = CreateActCtxW(&context);
    }

    ~RendererContext() {
        if (handle != INVALID_HANDLE_VALUE) ReleaseActCtx(handle);
    }
};
}

MpcVrScope::MpcVrScope(REFCLSID clsid) {
    if (clsid != CLSID_MPCVR) return;
    static const RendererContext context;
    if (context.handle != INVALID_HANDLE_VALUE && !ActivateActCtx(context.handle, &cookie)) {
        cookie = 0;
    }
}

MpcVrScope::~MpcVrScope() {
    if (cookie) DeactivateActCtx(0, cookie);
}

HRESULT canopy_check_renderer(REFCLSID clsid) {
    if (clsid != CLSID_MPCVR) return CheckFilterCLSID(clsid);
    MpcVrScope scope(clsid);
    return renderer_factory();
}
