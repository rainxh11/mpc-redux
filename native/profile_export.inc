// Inserted after MPC-BE's recursive registry writer in mplayerc.cpp.
// Rust stages the export beside the chosen destination and publishes only
// after this function closes the file and reports a complete write.
static bool write_registry_backup(const wchar_t* path) {
    FILE* stream = nullptr;
    if (_wfopen_s(&stream, path, L"wt,ccs=UNICODE") != 0 || !stream) return false;
    std::unique_ptr<FILE, decltype(&fclose)> close(stream, &fclose);
    {
        // CStdioFile borrows a FILE* passed into its constructor.
        CStdioFile file(stream);
        file.WriteString(L"Windows Registry Editor Version 5.00\n\n");
        if (!ExportRegistryKey(file, HKEY_CURRENT_USER, L"Software\\MPC-BE")) return false;
        file.Flush();
    }
    return fclose(close.release()) == 0;
}

extern "C" int mpc_export_settings(const wchar_t* path, const wchar_t* destination, int registry) {
    try {
        auto& profile = AfxGetProfile();
        if (profile.UsesRedux()) {
            if (registry != 2) return -1;
            AfxGetAppSettings().SaveSettings();
            return profile.SaveRedux() ? 2 : 0;
        }
        if (registry == 2) return -1;
        if ((profile.GetSettingsLocation() == SETS_REGISTRY) != !!registry) return -1;
        if (!registry) {
            std::error_code ec;
            if (std::filesystem::equivalent(profile.GetIniPath().GetString(), destination, ec)) return -2;
        }
        auto& s = AfxGetAppSettings();
        struct RestorePage {
            CAppSettings& settings;
            UINT page;
            ~RestorePage() { settings.nLastUsedPage = page; }
        } restore{s, s.nLastUsedPage};
        s.nLastUsedPage = 0;
        s.SaveSettings();
        if (registry) return write_registry_backup(path);
        return !!CopyFileW(profile.GetIniPath(), path, FALSE);
    } catch (CException* error) {
        error->Delete();
    } catch (...) {}
    return 0;
}

// The unused legacy page is still compiled into the native project. Keep
// its command routed to the GPUI settings window, with no second picker.
void CMPlayerCApp::ExportSettings() {
    extern BOOL canopy_queue(UINT);
    canopy_queue(ID_VIEW_OPTIONS);
}
