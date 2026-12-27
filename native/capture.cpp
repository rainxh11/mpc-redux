#include "stdafx.h"
#include "MainFrm.h"
#include <algorithm>
#include <iterator>

// Project the existing CPlayerCaptureDialog on the GUI thread. Only the
// explicit GPUI actions below notify MPC-BE. Reading fields never initializes
// a device, activates a codec, rebuilds the graph or starts recording.
namespace {
enum Kind { Choice, Check, Integer, Rate, Destination };
struct Field {
    int id;
    Kind kind;
    int tab;
    const char* label;
};
constexpr Field fields[] = {
    {IDC_COMBO4, Choice, 0, "Video input"},
    {IDC_COMBO1, Choice, 0, "Video format"},
    {IDC_COMBO5, Choice, 0, "Resolution"},
    {IDC_EDIT1, Integer, 0, "Width"},
    {IDC_EDIT2, Integer, 0, "Height"},
    {IDC_EDIT3, Rate, 0, "Frames per second"},
    {IDC_COMBO3, Choice, 0, "Audio input"},
    {IDC_COMBO2, Choice, 0, "Audio format"},
    {IDC_COMBO6, Choice, 0, "Sample format"},

    {IDC_CHECK1, Check, 1, "Record video"},
    {IDC_CHECK2, Check, 1, "Video preview"},
    {IDC_COMBO7, Choice, 1, "Video encoder"},
    {IDC_COMBO9, Choice, 1, "Output format"},
    {IDC_COMBO10, Choice, 1, "Output resolution"},
    {IDC_EDIT5, Integer, 1, "Video buffers"},

    {IDC_CHECK3, Check, 2, "Record audio"},
    {IDC_CHECK4, Check, 2, "Audio preview"},
    {IDC_COMBO8, Choice, 2, "Audio encoder"},
    {IDC_COMBO12, Choice, 2, "Output format"},
    {IDC_COMBO11, Choice, 2, "Sample format"},
    {IDC_EDIT6, Integer, 2, "Audio buffers"},
    {IDC_CHECK5, Check, 2, "Separate WAV file"},

    {IDC_COMBO14, Choice, 3, "Container"},
    {IDC_EDIT4, Destination, 3, "Save as"},
};
enum State { Closed, Busy, Ready, Recording, Unsupported, Unavailable };

void copy_text(const CStringW& text, wchar_t* output, int capacity) {
    const int n = (std::min)(text.GetLength(), capacity - 1);
    wmemcpy(output, text.GetString(), n);
    output[n] = 0;
}
}

struct CaptureInfo {
    const char* label;
    int kind, tab, enabled, selected, count;
};

struct CanopyCapture {
    static State state(HWND& dialog) {
        dialog = nullptr;
        auto* f = DYNAMIC_DOWNCAST(CMainFrame, AfxGetMainWnd());
        if (!f || !::IsWindow(f->GetSafeHwnd())) return Unavailable;
        if (f->m_eMediaLoadState == MLS_LOADING || f->m_eMediaLoadState == MLS_CLOSING) return Busy;
        if (f->m_eMediaLoadState != MLS_LOADED || f->GetPlaybackMode() != PM_CAPTURE) return Closed;
        // BDA tuners also use PM_CAPTURE but have no analog recording graph.
        if (!f->m_pVidCap && !f->m_pAudCap) return Unsupported;
        const HWND h = f->m_wndCaptureBar.m_capdlg.GetSafeHwnd();
        if (!::IsWindow(h)) return Unavailable;
        dialog = h;
        return f->m_bCapturing ? Recording : Ready;
    }
};

extern "C" int mpc_capture_state(int* canRecord) {
    HWND dialog;
    const State state = CanopyCapture::state(dialog);
    *canRecord = dialog && ::IsWindowEnabled(::GetDlgItem(dialog, IDC_BUTTON2));
    return state;
}

extern "C" int mpc_capture_read(int index, int choice, CaptureInfo* info, wchar_t* out, int capacity) {
    if (index < 0 || size_t(index) >= std::size(fields) || !out || capacity <= 0 || !info) return 0;
    HWND dialog;
    CanopyCapture::state(dialog);
    if (!dialog) return 0;
    const Field& field = fields[index];
    HWND control = ::GetDlgItem(dialog, field.id);
    *info = {field.label, field.kind, field.tab, ::IsWindowEnabled(control), -1, 0};
    out[0] = 0;
    if (!control) return 1;
    if (field.kind == Choice) {
        info->count = int(::SendMessageW(control, CB_GETCOUNT, 0, 0));
        info->selected = int(::SendMessageW(control, CB_GETCURSEL, 0, 0));
        if (info->count <= 0) info->enabled = 0;
        const int item = choice < 0 ? info->selected : choice;
        if (item >= 0 && item < info->count) {
            const int n = int(::SendMessageW(control, CB_GETLBTEXTLEN, item, 0));
            if (n >= 0) {
                CStringW text;
                ::SendMessageW(control, CB_GETLBTEXT, item, reinterpret_cast<LPARAM>(text.GetBuffer(n + 1)));
                text.ReleaseBuffer();
                copy_text(text, out, capacity);
            }
        }
    } else if (field.kind == Check) {
        info->selected = int(::SendMessageW(control, BM_GETCHECK, 0, 0));
    } else {
        if (field.kind == Destination) info->enabled = ::IsWindowEnabled(::GetDlgItem(dialog, IDC_BUTTON3));
        ::GetWindowTextW(control, out, capacity);
    }
    return 1;
}

extern "C" int mpc_capture_change(int index, int choice, const wchar_t* text) {
    if (index < 0 || size_t(index) >= std::size(fields)) return 0;
    HWND dialog;
    if (CanopyCapture::state(dialog) != Ready) return 0;
    const Field& field = fields[index];
    const int id = field.kind == Destination ? IDC_BUTTON3 : field.id;
    HWND control = ::GetDlgItem(dialog, id);
    if (!control || !::IsWindowEnabled(control)) return 0;
    if (field.kind == Choice) {
        if (choice < 0 || choice >= ::SendMessageW(control, CB_GETCOUNT, 0, 0)) return 0;
        if (::SendMessageW(control, CB_SETCURSEL, choice, 0) == CB_ERR) return 0;
        ::SendMessageW(dialog, WM_COMMAND, MAKEWPARAM(id, CBN_SELCHANGE), reinterpret_cast<LPARAM>(control));
    } else if (field.kind == Check || field.kind == Destination) {
        // Preserve the native three-state preview cycle and Save As dialog.
        ::SendMessageW(control, BM_CLICK, 0, 0);
    } else {
        if (!text || !*text || !::SetWindowTextW(control, text)) return 0;
        // Buffer edits persist via EN_CHANGE. Geometry and frame rate use Set.
        if (field.tab == 0) ::SendDlgItemMessageW(dialog, IDC_BUTTON1, BM_CLICK, 0, 0);
    }
    return 1;
}

extern "C" int mpc_capture_record(int start) {
    HWND dialog;
    // A stale Stop click after MPC-BE's low-space timer must never start capture.
    if (CanopyCapture::state(dialog) != (start ? Ready : Recording)) return 0;
    if (!::IsWindowEnabled(::GetDlgItem(dialog, IDC_BUTTON2))) return 0;
    ::SendDlgItemMessageW(dialog, IDC_BUTTON2, BM_CLICK, 0, 0);
    return CanopyCapture::state(dialog) == (start ? Recording : Ready);
}
