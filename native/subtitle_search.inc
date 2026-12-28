// Included in PlayerPlaylistBar.cpp after StringToExistDirPaths. Snapshot the
// profile on the player thread, then use only the copied strings on the worker.
using SubtitlePathVisitor = void (*)(void*, const wchar_t*, size_t);

extern "C" void mpc_subtitle_paths(void* ctx, SubtitlePathVisitor visit)
{
    const auto& settings = AfxGetAppSettings();
    const auto emit = [&](const CStringW& value) {
        visit(ctx, value.GetString(), value.GetLength());
    };
    emit(settings.strSubtitlePaths);
    for (const auto& addon : settings.slSubtitlePathsAddons) emit(addon);
}

extern "C" void mpc_subtitle_matches(const wchar_t* video, const wchar_t* const* profile,
    size_t count, void* ctx, SubtitlePathVisitor visit)
{
    if (!video || !*video || !profile || !count || !visit || wcsstr(video, L"://")) return;
    try {
        std::vector<CStringW> paths, results;
        StringToExistDirPaths(GetFolderPath(video), profile[0], paths);
        for (size_t i = 1; i < count; ++i) paths.emplace_back(profile[i]);
        // Includes Subs\<video stem>\ even if the configured list is empty.
        Subtitle::GetSubFileNames(video, paths, results);
        for (const auto& value : results) visit(ctx, value.GetString(), value.GetLength());
    } catch (...) {
        // Folder and embedded choices remain available if the search fails.
    }
}
