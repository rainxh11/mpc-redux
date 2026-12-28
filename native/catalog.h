#pragma once
#include <functional>
#include <vector>

// Called on the player thread. Captured values must outlive this snapshot.
// Setters return empty CString on success, English error text on failure.
// Each page sets group before adding controls, and uses globally unique ids.
// A new catalog is built after changes. Indexes are local to one snapshot.
struct Catalog {
    using Labels = std::vector<CString>;
    template<class T> using Set = std::function<CString(T)>;
    using Action = std::function<CString()>;
    struct Row {
        CString id, group, label, help, disabled;
        int kind;
        CString value, factory;
        Labels choices;
        Set<CString> write;
        Set<HWND> show;
    };
    std::vector<Row> rows;
    CString group;
    CAppSettings& s;
    const CAppSettings& defaults;
    CMainFrame* frame;
    CComPtr<IBaseFilter> activeFilter;
    Catalog(CAppSettings& active, const CAppSettings& factory, CMainFrame* main)
        : s(active), defaults(factory), frame(main) {}

    Row& toggle(CString id, CString name, bool value, bool factory, Set<bool> set);
    Row& number(CString id, CString name, int value, int factory, int lo, int hi, Set<int> set);
    Row& decimal(CString id, CString name, double value, double factory, double lo, double hi, Set<double> set);
    Row& text(CString id, CString name, CString value, CString factory, Set<CString> set);
    // value and factory are zero-based indexes. Include an unavailable current device as a choice.
    Row& choice(CString id, CString name, int value, int factory, Labels labels, Set<int> set);
    Row& action(CString id, CString name, bool confirm, Action invoke);
    // Dialog actions run after GPUI releases its update borrow. The window
    // that invoked them is the owner, even if activation changes meanwhile.
    Row& dialog(CString id, CString name, bool confirm, Set<HWND> show);
    Row& color(CString id, CString name, COLORREF value, COLORREF factory, Set<COLORREF> set);
};
// Example inside void catalog_player(Catalog& c)
//   c.group=L"Interface";
//   auto& s=c.s;
//   c.toggle(L"player.x",L"Use X",s.bX,c.defaults.bX,[&s](bool v){s.bX=v;return CString();}).help=L"...";
// Do not capture local copies by reference, including the Catalog itself.
