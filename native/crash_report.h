#pragma once
void canopy_crash_start() noexcept;
void canopy_crash_stop() noexcept;
void canopy_crash_check(LPCWSTR);
int canopy_crash_signal(LPCWSTR);
void canopy_crash_display(HWND);
