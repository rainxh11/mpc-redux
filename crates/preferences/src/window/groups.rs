use super::*;

/// Native IDs are array indices. Group by the descriptor while retaining the
/// original identifier and search terms for each backend setting.
pub(super) fn section_for(s: &Setting) -> &str {
    match (s.group.as_str(), s.label.as_str()) {
        ("Playback", "Play count" | "Loop forever" | "Rewind after playback") => {
            "Repeat and finish"
        }
        ("Playback", "Speed step" | "Keep playback speed" | "Fast seek") => "Speed and seeking",
        (
            "Playback",
            "Preferred audio languages"
            | "Preferred subtitle languages"
            | "Use built-in track selection"
            | "Remember selected tracks",
        ) => "Languages and tracks",
        ("Playback", "Pause minimized video" | "Audio window") => "Player window",
        ("Playback", _) => "Opening files",
        ("Window size", "Snap to desktop edges" | "Remember window position") => "Window position",
        (
            "Video",
            "Keep aspect ratio"
            | "Avoid small upscales"
            | "Avoid small downscales"
            | "Compensate for monitor aspect ratio",
        ) => "Aspect ratio and scaling",
        ("Video", _) => "Video output",
        (
            "Audio",
            "External audio search paths" | "Autoload external audio" | "Prioritize external audio",
        ) => "External audio",
        ("Audio", _) => "Audio output",
        (
            "Processing",
            "Automatic volume control"
            | "Boost quiet audio"
            | "Normalization level"
            | "Release time",
        ) => "Volume normalization",
        ("Processing", "Enable audio time shift" | "Audio time shift (ms)") => "Audio timing",
        ("Processing", _) => "Channel mixing",
        (
            "Subtitles",
            "Renderer"
            | "Use default style"
            | "Forced subtitles only"
            | "Disable internal subtitles",
        ) => "Subtitle display",
        ("Subtitles", "Use Subresync") | ("Rendering", "Delay step (ms)") => "Timing",
        ("Subtitles", _) => "Subtitle files",
        (
            "Rendering",
            "Override placement" | "Horizontal position (%)" | "Vertical position (%)",
        ) => "Placement override",
        ("Rendering", _) => "Subtitle buffering",
        (
            "Subtitle font",
            "Character spacing"
            | "Rotation (degrees)"
            | "Horizontal scale (%)"
            | "Vertical scale (%)",
        ) => "Spacing and scale",
        ("Subtitle colors", label) if label.contains("opacity") => "Subtitle opacity",
        (
            "Online video",
            "Preferred video codec"
            | "Preferred audio codec"
            | "Allow high frame rate"
            | "Allow HDR"
            | "Prefer high audio bitrate"
            | "Preferred audio language",
        ) => "Stream preferences",
        ("Advanced", "Small jump (ms)" | "Medium jump (ms)" | "Large jump (ms)") => {
            "Seek distances"
        }
        ("Advanced", "FFmpeg executable" | "Merge streams with FFmpeg") => "FFmpeg",
        ("Advanced", "Minimum playlist duration (minutes)" | "Do not search in folders") => {
            "Playlists"
        }
        ("Advanced", "Hide pointer in windowed mode" | "Prevent minimize" | "Show zero hours") => {
            "Player window"
        }
        (
            "Advanced",
            "Check for updates automatically"
            | "Update check interval (days)"
            | "Write crash minidumps",
        ) => "Updates and diagnostics",
        ("Advanced", _) => "System integration",
        ("Media keys", _) if s.id.starts_with("media.") => "Media key bindings",
        ("WinLIRC", _) if s.id.starts_with("alias.") || s.id.starts_with("repeat.") => {
            "Remote commands"
        }
        (group, _) => group,
    }
}

fn symbol(name: &str) -> &'static str {
    match name {
        "Timeline" | "Seek distances" | "Speed and seeking" => "timeline",
        "Control background" | "On-screen display" => "layers",
        "Color palette" | "Subtitle colors" | "Subtitle opacity" => "appearance",
        "Window and motion" | "Window position" | "Player window" | "Window size" => "window",
        "Fullscreen" | "Aspect ratio and scaling" => "fullscreen",
        "History" | "Timing" | "Audio timing" => "clock",
        "Repeat and finish" => "repeat",
        "Track" | "Languages and tracks" | "Playlists" => "tracks",
        "Downloads" | "Updates and diagnostics" => "download",
        "Opening files" | "External audio" | "Subtitle files" => "folder",
        "Video output" | "Online video" | "Stream preferences" => "video",
        "Audio output" | "Volume normalization" => "volume",
        "Channel mixing" => "waveform",
        "Subtitle display" | "Subtitle buffering" => "subtitles",
        "Subtitle font" | "Spacing and scale" | "Subtitle outline" => "type",
        "Placement override" | "Subtitle position" => "position",
        "DVD" => "disc",
        "Network" | "WinLIRC" => "network",
        "Source filters" | "Audio decoders" | "Video decoders" | "FFmpeg" => "chip",
        "Media keys" | "Media key bindings" | "Remote commands" | "Keyboard" => "keyboard",
        _ => "advanced",
    }
}

pub(super) fn group_heading(name: &str, t: &Theme) -> Div {
    row()
        .flex_none()
        .gap(px(9.))
        .typeset(Type::GroupHeading)
        .child(icon(symbol(name), 18., t.accent))
        .child(name.to_owned())
}

pub(super) fn group_panel(name: &str, t: &Theme) -> Div {
    let hint = match name {
        "Video decoders" | "Audio decoders" => {
            Some("Choose which formats use the built-in decoder.")
        }
        "Source filters" => Some("Use the built-in reader to open these formats and streams."),
        "Seek distances" => Some("Set how far the forward and backward shortcuts jump."),
        "Subtitle opacity" => Some("0 is transparent and 255 is fully opaque."),
        _ => None,
    };
    column()
        .flex_none()
        .rounded(px(10.))
        .bg(rgb(t.raised).opacity(0.34))
        .border_1()
        .border_color(divider(t))
        .when(!name.is_empty(), |d| {
            d.child(
                column()
                    .px(px(12.))
                    .py(px(10.))
                    .gap(px(4.))
                    .border_b_1()
                    .border_color(divider(t))
                    .child(group_heading(name, t))
                    .when_some(hint, |d, text| d.child(editor::support(text, t))),
            )
        })
}
