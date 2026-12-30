#pragma once
#include <shobjidl.h>
#include "mpcvr.h"

extern "C" int mpc_pick_paths(HWND, LPCWSTR, LPCWSTR, int, int,
    const COMDLG_FILTERSPEC*, UINT, void*, void (*)(void*, LPCWSTR, size_t));

namespace settings_dialogs {
inline bool valid_owner(HWND owner) {
    return owner && GetWindowThreadProcessId(owner, nullptr) == GetCurrentThreadId()
        && GetAncestor(owner, GA_ROOT) == owner && IsWindowEnabled(owner);
}

// An empty path on success means Cancel. Keep the previous setting unchanged.
inline CString pick(HWND owner, LPCWSTR title, CString initial, CString& path,
                    const COMDLG_FILTERSPEC* filter = nullptr) {
    if (!valid_owner(owner)) return L"The Settings window is no longer available.";
    path.Empty();
    int result = mpc_pick_paths(owner, title, initial, 0, 0, filter, filter ? 1 : 0, &path,
        [](void* context, LPCWSTR value, size_t length) {
            static_cast<CString*>(context)->SetString(value, static_cast<int>(length));
        });
    if (result <= 0 || !valid_owner(owner)) path.Empty();
    if (result < 0 || (result > 0 && path.IsEmpty())) return L"Could not read the selected path.";
    return {};
}

// Keep both the filter and the title alive while external code pumps messages.
inline CString properties(HWND owner, CComPtr<IBaseFilter> filter, CString title) {
    if (!valid_owner(owner)) return L"The owning window is no longer available.";
    CComQIPtr<ISpecifyPropertyPages> pages = filter.p;
    if (!pages) return L"This filter has no property pages.";
    CAUUID ids{};
    HRESULT hr = pages->GetPages(&ids);
    CComHeapPtr<GUID> release(ids.pElems);
    if (FAILED(hr) || !ids.cElems || !ids.pElems) return L"No property pages are available.";
    if (!valid_owner(owner)) return L"The owning window is no longer available.";
    IUnknown* object = filter;
    CLSID clsid = CLSID_NULL;
    filter->GetClassID(&clsid);
    MpcVrScope scope(clsid);
    hr = OleCreatePropertyFrame(owner, 0, 0, title, 1, &object, ids.cElems, ids.pElems, 0, 0, nullptr);
    return FAILED(hr) ? CString(L"Could not open the property pages.") : CString();
}
}
