// scripts/check-settings-dialogs.ps1 builds this without the player or a profile.
#define NOMINMAX
#include <Windows.h>
#include <atlbase.h>
#include <atlstr.h>
#include <dshow.h>
#include <olectl.h>
#include <shobjidl.h>
#include <clocale>
#include <cstdio>
#include <cstdlib>
#include <thread>

#define CHECK(test) do { if (!(test)) { \
    std::fprintf(stderr, "Settings dialog check failed at line %d: %s\n", __LINE__, #test); \
    std::exit(1); \
} } while (false)

struct CAppSettings {};
struct CMainFrame {};
struct CException {
    void Delete() {}
    void GetErrorMessage(wchar_t*, int) {}
};
static CAppSettings& AfxGetAppSettings() { static CAppSettings s; return s; }
static CMainFrame* AfxGetMainFrame() { return nullptr; }
static HRESULT propertyFrame(HWND, UINT, UINT, LPCOLESTR, ULONG, LPUNKNOWN*, ULONG, LPCLSID, LCID, DWORD, LPVOID);
#define OleCreatePropertyFrame propertyFrame
#include "../native/catalog.cpp"
#undef OleCreatePropertyFrame

const CAppSettings& canopy_defaults() { static CAppSettings defaults; return defaults; }
void catalog_mouse(Catalog&) {}
void catalog_network(Catalog&) {}
void catalog_av(Catalog&) {}
void catalog_formats(Catalog& c, bool only) {
    if (only) c.action(L"formats.icons", L"Icons", false, [] { return CString(); });
}
void catalog_readers(Catalog&) {}
void catalog_decoders(Catalog&) {}
void catalog_videodec(Catalog&) {}

static HWND settings;
static int writes, picks, frames;
static CString saved, selected;
static std::weak_ptr<int> callback;
enum class Result { File, Folder, Cancel, Error, Missing, DisableOwner, ReplaceCatalog };
static Result result;

void catalog_general(Catalog& c) {
    auto lifetime = std::make_shared<int>(1);
    callback = lifetime;
    c.action(L"normal", L"Apply", false, [] { ++writes; return CString(); });
    c.dialog(L"file", L"Logo", false, [lifetime](HWND owner) {
        CHECK(owner == settings && IsWindowEnabled(owner));
        static const COMDLG_FILTERSPEC filter{L"Images", L"*.png;*.jpg"};
        auto error = settings_dialogs::pick(owner, L"Choose logo", L"C:\\Old.png", selected, &filter);
        if (error.IsEmpty() && !selected.IsEmpty()) saved = selected;
        return error;
    });
    c.dialog(L"folder", L"Location", true, [](HWND owner) {
        return settings_dialogs::pick(owner, L"Choose folder", L"C:\\Old", selected);
    });
    c.dialog(L"disabled", L"Unavailable", false, [](HWND) {
        CHECK(false);
        return CString();
    }).disabled = L"Disabled by test";
}

extern "C" int mpc_pick_paths(HWND owner, LPCWSTR title, LPCWSTR initial, int history, int multiple,
    const COMDLG_FILTERSPEC* filters, UINT count, void* context, void (*emit)(void*, LPCWSTR, size_t)) {
    ++picks;
    CHECK(owner == settings && !history && !multiple && selected.IsEmpty());
    if (result == Result::Folder) {
        CHECK(!wcscmp(title, L"Choose folder") && !wcscmp(initial, L"C:\\Old"));
        CHECK(!filters && !count);
        emit(context, L"C:\\New", 6);
        return 1;
    }
    CHECK(!wcscmp(title, L"Choose logo") && !wcscmp(initial, L"C:\\Old.png"));
    CHECK(count == 1 && filters && !wcscmp(filters->pszName, L"Images"));
    CHECK(!wcscmp(filters->pszSpec, L"*.png;*.jpg"));
    if (result == Result::ReplaceCatalog) {
        auto old = callback;
        CHECK(mpc_catalog_open(0) == 4);
        CHECK(!old.expired()); // The dispatcher's copy must still own the original callback.
    }
    if (result == Result::Missing) return 1;
    if (result == Result::DisableOwner) EnableWindow(owner, FALSE);
    // Even a provider that emits before cancelling or failing must leave no partial selection.
    emit(context, L"C:\\New.png trailing data", 10);
    if (result == Result::Cancel) return 0;
    if (result == Result::Error) return -1;
    return 1;
}

static IBaseFilter* active;
static HRESULT frameResult;
struct Pages final : IBaseFilter, ISpecifyPropertyPages {
    ULONG refs = 1;
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        *out = nullptr;
        if (iid == IID_IUnknown || iid == __uuidof(IBaseFilter)) *out = static_cast<IBaseFilter*>(this);
        else if (iid == IID_ISpecifyPropertyPages) *out = static_cast<ISpecifyPropertyPages*>(this);
        else return E_NOINTERFACE;
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override {
        if (--refs) return refs;
        active = nullptr;
        delete this;
        return 0;
    }
    HRESULT STDMETHODCALLTYPE GetPages(CAUUID* ids) override {
        ids->cElems = 1;
        ids->pElems = static_cast<GUID*>(CoTaskMemAlloc(sizeof(GUID)));
        CHECK(ids->pElems);
        *ids->pElems = IID_ISpecifyPropertyPages;
        if (result == Result::DisableOwner) EnableWindow(settings, FALSE);
        canopy_release_catalog(); // The provider may invalidate the source filter and title.
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetClassID(CLSID*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE Stop() override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE Pause() override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE Run(REFERENCE_TIME) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetState(DWORD, FILTER_STATE*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE SetSyncSource(IReferenceClock*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetSyncSource(IReferenceClock**) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE EnumPins(IEnumPins**) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE FindPin(LPCWSTR, IPin**) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE QueryFilterInfo(FILTER_INFO*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE JoinFilterGraph(IFilterGraph*, LPCWSTR) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE QueryVendorInfo(LPWSTR*) override { return E_NOTIMPL; }
};

static HRESULT propertyFrame(HWND owner, UINT, UINT, LPCOLESTR title, ULONG objects,
    LPUNKNOWN* filters, ULONG count, LPCLSID ids, LCID, DWORD, LPVOID) {
    ++frames;
    CHECK(owner == settings && !wcscmp(title, L"Logo"));
    CHECK(objects == 1 && active && filters && *filters == active);
    CHECK(count == 1 && ids && *ids == IID_ISpecifyPropertyPages);
    return frameResult;
}

static CString properties(HRESULT response) {
    CHECK(mpc_catalog_open(0) == 4);
    frameResult = response;
    active = new Pages;
    current->activeFilter.Attach(active);
    auto error = settings_dialogs::properties(settings, current->activeFilter, current->rows[1].label);
    CHECK(!active && !current);
    return error;
}

static HWND hiddenWindow(HWND parent = nullptr) {
    HWND window = CreateWindowExW(0, L"STATIC", L"", parent ? WS_CHILD : WS_OVERLAPPEDWINDOW,
        0, 0, 400, 280, parent, nullptr, GetModuleHandleW(nullptr), nullptr);
    CHECK(window && !IsWindowVisible(window));
    return window;
}

static void rejectOwner(HWND owner) {
    CHECK(!mpc_catalog_dialog(L"file", owner));
    CHECK(!settings_dialogs::pick(owner, L"Never shown", {}, selected).IsEmpty());
    CHECK(!picks);
}

int main() {
    CHECK(mpc_catalog_open(1) == 1);
    CHECK(!mpc_catalog_set(L"normal", L"1") && writes == 0);
    CHECK(!mpc_catalog_is_dialog(L"file"));
    settings = hiddenWindow();
    CHECK(mpc_catalog_open(0) == 4);
    Info row{};
    CHECK(mpc_catalog_get(1, &row) && row.kind == 5 && mpc_catalog_is_dialog(row.id));
    CHECK(mpc_catalog_get(2, &row) && row.kind == 6 && mpc_catalog_is_dialog(row.id));
    CHECK(!mpc_catalog_is_dialog(L"normal") && !mpc_catalog_is_dialog(L"unknown"));
    CHECK(!mpc_catalog_set(L"file", L"") && !mpc_catalog_set(L"normal", nullptr));
    CHECK(!mpc_catalog_dialog(L"normal", settings) && !writes);
    CHECK(mpc_catalog_set(L"normal", L"") && writes == 1 && !*mpc_catalog_error());
    CHECK(!mpc_catalog_dialog(L"disabled", settings));
    CHECK(!wcscmp(mpc_catalog_error(), L"Disabled by test"));
    CHECK(!mpc_catalog_dialog(L"unknown", settings));
    rejectOwner(nullptr);
    rejectOwner(hiddenWindow(settings));
    auto stale = hiddenWindow();
    CHECK(DestroyWindow(stale));
    rejectOwner(stale);
    EnableWindow(settings, FALSE);
    rejectOwner(settings);
    EnableWindow(settings, TRUE);
    std::thread([] { CHECK(!settings_dialogs::valid_owner(settings)); }).join();

    result = Result::File;
    CHECK(mpc_catalog_dialog(L"file", settings) && saved == L"C:\\New.png");
    result = Result::Folder;
    CHECK(mpc_catalog_dialog(L"folder", settings) && selected == L"C:\\New");
    CHECK(picks == 2);
    saved = L"previous";
    for (auto outcome : {Result::Cancel, Result::Error, Result::Missing, Result::DisableOwner}) {
        result = outcome;
        selected = L"stale";
        CHECK(mpc_catalog_dialog(L"file", settings) == (result == Result::Cancel));
        CHECK((*mpc_catalog_error() == 0) == (result == Result::Cancel));
        CHECK(selected.IsEmpty() && saved == L"previous");
        EnableWindow(settings, TRUE);
    }
    result = Result::ReplaceCatalog;
    auto old = callback;
    CHECK(!old.expired() && mpc_catalog_dialog(L"file", settings) && old.expired());
    CHECK(picks == 7 && saved == L"C:\\New.png");
    CHECK(properties(S_OK).IsEmpty() && frames == 1);
    CHECK(!properties(E_FAIL).IsEmpty() && frames == 2);
    result = Result::DisableOwner;
    CHECK(!properties(S_OK).IsEmpty() && frames == 2);
    EnableWindow(settings, TRUE);
    CHECK(!mpc_catalog_is_dialog(L"file") && !mpc_catalog_dialog(L"file", settings));
    CHECK(!IsWindowVisible(settings) && DestroyWindow(settings));
    std::puts("Settings dialog routing, ownership, selection and reentrancy passed.");
}
