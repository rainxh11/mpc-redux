// Included by bridge.cpp. The caller invokes this on the player GUI thread,
// including during startup when the main window is not yet available.
extern "C" void mpc_interface_style(mpc_interface* out) {
    if (!out) return;
    const auto& settings = AfxGetAppSettings();
    const auto rgb = [](COLORREF color) -> uint32_t {
        return (static_cast<uint32_t>(GetRValue(color)) << 16) |
               (static_cast<uint32_t>(GetGValue(color)) << 8) |
               static_cast<uint32_t>(GetBValue(color));
    };
    out->dark = settings.bUseDarkTheme ? 1 : 0;
    out->menus = settings.bDarkMenu ? 1 : 0;
    out->title = settings.bDarkTitle ? 1 : 0;
    out->dialogs = settings.bDarkDialogs ? 1 : 0;
    out->brightness = (std::clamp)(settings.nThemeBrightness, 0, 100);
    out->red = (std::clamp)(settings.nThemeRed, 0, 255);
    out->green = (std::clamp)(settings.nThemeGreen, 0, 255);
    out->blue = (std::clamp)(settings.nThemeBlue, 0, 255);
    out->face = rgb(settings.clrFaceABGR);
    out->outline = rgb(settings.clrOutlineABGR);
}
