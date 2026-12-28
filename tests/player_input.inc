// Linked only by tests/input-overlay.ps1. Run on the test window's own STA.
#include <shobjidl.h>
#include <fstream>

namespace input_test {
static const UINT message = RegisterWindowMessageW(L"MPC-REDUX.TestInput");
static HWINSTA original = nullptr, station = nullptr;
static DWORD sequence = 0;
static std::wstring link;

static bool isolated() {
    WCHAR name[128]{};
    auto current = GetProcessWindowStation();
    return current && current == station && current != original &&
        GetUserObjectInformationW(current, UOI_NAME, name, sizeof(name), nullptr) &&
        wcsncmp(name, L"Service-", 8) == 0;
}

// The player drains its queue on the UI thread. Restore the station immediately
// after the paste command has run, before handling the next command or painting.
static void restore() {
    if (!original) return;
    if (isolated() && sequence && OpenClipboard(nullptr)) {
        if (GetClipboardSequenceNumber() == sequence) EmptyClipboard();
        CloseClipboard();
    }
    if (!SetProcessWindowStation(original)) ExitProcess(51);
    if (station) CloseWindowStation(station);
    original = station = nullptr;
    sequence = 0;
}

static bool copy(const std::wstring& text) {
    original = GetProcessWindowStation();
    station = CreateWindowStationW(nullptr, 0, MAXIMUM_ALLOWED, nullptr);
    if (!original || !station || !SetProcessWindowStation(station) || !isolated()) return false;
    const size_t bytes = (text.size() + 1) * sizeof(wchar_t);
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, bytes);
    void* buffer = data ? GlobalLock(data) : nullptr;
    if (buffer) {
        memcpy(buffer, text.c_str(), bytes);
        GlobalUnlock(data);
        if (OpenClipboard(nullptr)) {
            if (isolated() && CountClipboardFormats() == 0 && EmptyClipboard()
                && SetClipboardData(CF_UNICODETEXT, data)) {
                data = nullptr;
            }
            CloseClipboard();
        }
    }
    if (data) GlobalFree(data);
    if (!buffer || data) return false;
    sequence = GetClipboardSequenceNumber();
    return true;
}

static int paste(HWND ui, const std::wstring& value) {
    BYTE saved[256], keys[256]{};
    if (original || !pending.empty() || !GetKeyboardState(saved)) return 11;
    keys[VK_CONTROL] = keys[VK_LCONTROL] = 0x80;
    if (!SetKeyboardState(keys)) return 12;
    const LPARAM flags = 1 | (MapVirtualKeyW('V', MAPVK_VK_TO_VSC) << 16);
    SendMessageW(ui, WM_KEYDOWN, 'V', flags);
    SendMessageW(ui, WM_KEYUP, 'V', flags | 0xc0000000);
    if (!SetKeyboardState(saved)) ExitProcess(52);
    if (pending.size() != 1 || pending.front() != ID_ADDTOPLAYLISTROMCLIPBOARD) return 13;
    link = value;
    return 1;
}

static int dispatch(int id) {
    if (id == ID_ADDTOPLAYLISTROMCLIPBOARD && !link.empty()) {
        if (!copy(link)) {
            restore();
            ExitProcess(53);
        }
        link.clear();
    }
    return id;
}

static int drop(HWND ui, const std::wstring& file) {
    // Obtain this process's registered OLE target. Use the shell's own data
    // object so the platform must negotiate and decode a real CF_HDROP.
    CComPtr<IDropTarget> target = static_cast<IDropTarget*>(GetPropW(ui, L"OleDropTargetInterface"));
    if (!target) return 21;
    CComPtr<IShellItem> item;
    CComPtr<IDataObject> data;
    if (FAILED(SHCreateItemFromParsingName(file.c_str(), nullptr, IID_PPV_ARGS(&item))) ||
        FAILED(item->BindToHandler(nullptr, BHID_DataObject, IID_PPV_ARGS(&data)))) return 22;
    RECT rect;
    if (!GetWindowRect(ui, &rect)) return 23;
    POINTL point{(rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2};
    DWORD effect = DROPEFFECT_COPY;
    if (FAILED(target->DragEnter(data, MK_LBUTTON, point, &effect))) return 24;
    point.x += 10;
    if (!effect || FAILED(target->DragOver(MK_LBUTTON, point, &effect)) || !effect) {
        target->DragLeave();
        return 25;
    }
    return SUCCEEDED(target->Drop(data, 0, point, &effect)) && effect ? 1 : 26;
}

static int run(HWND ui, WPARAM action) {
    WCHAR path[MAX_PATH]{};
    if (!GetEnvironmentVariableW(L"REDUX_TEST_INPUT", path, MAX_PATH)) return 30;
    std::ifstream in(path, std::ios::binary);
    WCHAR text[4096]{};
    in.read(reinterpret_cast<char*>(text), sizeof(text));
    if (!in.gcount() || in.gcount() >= sizeof(text) || in.gcount() % 2) return 31;
    if (action == 1) return paste(ui, text);
    if (action == 2) return drop(ui, text);
    return 32;
}
}
