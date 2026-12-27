#pragma once
void canopy_check_alert(LPCWSTR);
int canopy_message(HWND, LPCWSTR, LPCWSTR, UINT);
inline int canopy_message(LPCWSTR message, LPCWSTR title, UINT flags) {
    return canopy_message(nullptr, message, title, flags);
}
inline int canopy_notice(LPCWSTR message, UINT flags = MB_OK, UINT = 0) {
    return canopy_message(nullptr, message, L"MPC-REDUX", flags);
}
