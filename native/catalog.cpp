#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "settings_dialogs.h"
#include <cmath>
#include <cwctype>
#include <memory>
#include <set>

namespace {
CString integer(int number) {
    CString out;
    out.Format(L"%d", number);
    return out;
}
CString real(double number) {
    CString out;
    out.Format(L"%.12g", number);
    out.Replace(L',', L'.');
    return out;
}
CString hex_color(COLORREF c) {
    CString out;
    out.Format(L"#%02X%02X%02X", GetRValue(c), GetGValue(c), GetBValue(c));
    return out;
}
}

Catalog::Row& Catalog::toggle(CString id, CString name, bool value, bool factory, Set<bool> set) {
    rows.push_back({id,group,name,{}, {},0,integer(value),integer(factory),{},[set](CString input) {
        if (input != L"0" && input != L"1") return CString(L"Choose on or off.");
        return set(input == L"1");
    }});
    return rows.back();
}
Catalog::Row& Catalog::number(CString id, CString name, int value, int factory, int lo, int hi, Set<int> set) {
    rows.push_back({id,group,name,{}, {},1,integer(value),integer(factory),{},[lo,hi,set](CString input) {
        wchar_t* end = nullptr;
        errno = 0;
        long n = wcstol(input, &end, 10);
        if (input.IsEmpty() || *end || errno == ERANGE || n < lo || n > hi)
            return CString(L"Enter a whole number between ") + integer(lo) + L" and " + integer(hi) + L".";
        return set(n);
    }});
    return rows.back();
}
Catalog::Row& Catalog::decimal(CString id, CString name, double value, double factory, double lo, double hi, Set<double> set) {
    rows.push_back({id,group,name,{}, {},4,real(value),real(factory),{},[lo,hi,set](CString input) {
        wchar_t* end = nullptr;
        auto locale = _create_locale(LC_NUMERIC, "C");
        double n = _wcstod_l(input,&end,locale);
        _free_locale(locale);
        if (input.IsEmpty() || *end || !std::isfinite(n) || n < lo || n > hi)
            return CString(L"Enter a number between ") + real(lo) + L" and " + real(hi) + L".";
        return set(n);
    }});
    return rows.back();
}
Catalog::Row& Catalog::choice(CString id, CString name, int value, int factory, Labels labels, Set<int> set) {
    auto& item = number(id,name,value,factory,0,int(labels.size())-1,set);
    item.kind = 2;
    item.choices = std::move(labels);
    return item;
}
Catalog::Row& Catalog::text(CString id, CString name, CString value, CString factory, Set<CString> set) {
    rows.push_back({id,group,name,{}, {},3,value,factory,{},std::move(set)});
    return rows.back();
}
Catalog::Row& Catalog::action(CString id, CString name, bool confirm, Action invoke) {
    rows.push_back({id,group,name,{}, {},confirm ? 6 : 5,{}, {},{},[invoke](CString) {return invoke();}});
    return rows.back();
}
Catalog::Row& Catalog::dialog(CString id, CString name, bool confirm, Set<HWND> show) {
    rows.push_back({id,group,name,{}, {},confirm ? 6 : 5,{}, {},{}, {},std::move(show)});
    return rows.back();
}
Catalog::Row& Catalog::color(CString id, CString name, COLORREF value, COLORREF factory, Set<COLORREF> set) {
    return text(id,name,hex_color(value),hex_color(factory),[set](CString input) {
        if (input.GetLength()!=7 || input[0]!=L'#' || input.Mid(1).SpanIncluding(L"0123456789ABCDEFabcdef").GetLength()!=6)
            return CString(L"Enter a color in #RRGGBB format.");
        unsigned n = wcstoul(input.GetString()+1,nullptr,16);
        return set(RGB(n>>16,(n>>8)&255,n&255));
    });
}

const CAppSettings& canopy_defaults();
void catalog_mouse(Catalog&);
void catalog_general(Catalog&);
void catalog_network(Catalog&);
void catalog_av(Catalog&);
void catalog_formats(Catalog&, bool);
void catalog_readers(Catalog&);
void catalog_decoders(Catalog&);
void catalog_videodec(Catalog&);

namespace {
std::unique_ptr<Catalog> current;
CString failure;
struct Info {
    const wchar_t *id, *group, *name, *help, *disabled, *value, *factory;
    int kind, count;
};
}

// Only build dynamic device and association lists when opening Settings.
// Rust copies each string before the next catalog is built. No pointers cross threads.
// Drop retained COM interfaces while the player thread is still initialized.
extern "C" void canopy_release_catalog() { current.reset(); }

extern "C" int mpc_catalog_open(int formatsOnly) {
    try {
        auto next = std::make_unique<Catalog>(AfxGetAppSettings(), canopy_defaults(),
            formatsOnly ? nullptr : AfxGetMainFrame());
        if (formatsOnly) {
            catalog_formats(*next, true);
        } else {
            catalog_general(*next);
            catalog_mouse(*next);
            catalog_network(*next);
            catalog_av(*next);
            catalog_formats(*next, false);
            catalog_readers(*next);
            catalog_decoders(*next);
            catalog_videodec(*next);
        }
        std::set<CString> ids;
        for (const auto& row : next->rows) {
            if (row.id.IsEmpty() || !ids.insert(row.id).second) {
                failure = L"Duplicate setting identifier: " + row.id;
                return -1;
            }
        }
        current = std::move(next);
        return int(current->rows.size());
    } catch (CException* e) { e->Delete(); } catch (...) {}
    failure = L"Could not read player options.";
    return -1;
}
extern "C" int mpc_catalog_get(int i, Info* info) {
    if (!info || !current || i<0 || size_t(i)>=current->rows.size()) return 0;
    const auto& r = current->rows[i];
    *info = {r.id,r.group,r.label,r.help,r.disabled,r.value,r.factory,r.kind,int(r.choices.size())};
    return 1;
}
extern "C" const wchar_t* mpc_catalog_choice(int i, int j) {
    if (!current || i<0 || size_t(i)>=current->rows.size()) return nullptr;
    const auto& choices = current->rows[i].choices;
    return j>=0 && size_t(j)<choices.size() ? choices[j].GetString() : nullptr;
}
extern "C" const wchar_t* mpc_catalog_error() { return failure.GetString(); }
extern "C" int mpc_catalog_is_dialog(const wchar_t* id) {
    if (!id || !current) return 0;
    for (const auto& row : current->rows) if (row.id == id) return !!row.show;
    return 0;
}
static int apply_catalog_row(const wchar_t* id, const wchar_t* value, HWND owner) {
    try {
        if (id && current) for (const auto& row : current->rows) {
            if (row.id != id) continue;
            // A provider can pump messages and replace the entire catalog.
            // Keep the callback alive and avoid reading the row after invoking it.
            if (!row.disabled.IsEmpty()) {
                failure = row.disabled;
            } else if (row.show && !value && settings_dialogs::valid_owner(owner)) {
                auto show = row.show;
                failure = show(owner);
            } else if (row.write && value && !owner) {
                auto write = row.write;
                failure = write(value);
            } else {
                failure = L"Open this option from the Settings window.";
            }
            return failure.IsEmpty();
        }
        failure=L"This option is no longer available.";
    } catch (CException* e) {
        wchar_t error[512]{};
        e->GetErrorMessage(error,512);
        failure=error;
        e->Delete();
    } catch (...) { failure=L"The player could not apply this setting."; }
    return 0;
}
extern "C" int mpc_catalog_set(const wchar_t* id, const wchar_t* value) {
    return apply_catalog_row(id, value, nullptr);
}
extern "C" int mpc_catalog_dialog(const wchar_t* id, HWND owner) {
    return apply_catalog_row(id, nullptr, owner);
}
