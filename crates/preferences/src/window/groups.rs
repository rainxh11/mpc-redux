use super::*;

/// Native IDs are array indices. Group by the descriptor while retaining the
/// original identifier and search terms for each backend setting.
pub(super) fn section_for(s: &Setting) -> &str {
    match (s.group.as_str(), s.label.as_str()) {
        (
            "Mouse › Buttons",
            "Speed up while holding the left button" | "Hold speed multiplier" | "Hold delay",
        ) => "Mouse › Press and hold",
        ("Interface", label)
            if label.starts_with("Theme ")
                || label.starts_with("Dark ")
                || matches!(label, "Use dark theme" | "Reset theme colors") =>
        {
            "Interface colors"
        }
        ("Interface", label)
            if label.starts_with("Seek preview")
                || label.contains("tooltip")
                || label == "Show chapter markers" =>
        {
            "Timeline"
        }
        ("On-screen display", label) if label.starts_with("OSD ") => "Message appearance",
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
            | "Default video frame"
            | "Upscaling"
            | "Downscaling"
            | "Avoid small upscales"
            | "Avoid small downscales"
            | "Compensate for monitor aspect ratio",
        ) => "Aspect ratio and scaling",
        (
            "Video",
            "Reset Direct3D device"
            | "Direct3D device"
            | "EVR buffers"
            | "Output range"
            | "Presentation mode"
            | "Surface format",
        ) => "Presentation",
        (
            "Color correction",
            "Color management" | "Input type" | "Ambient light" | "Rendering intent",
        ) => "Color management",
        (
            "Web server",
            "Web root"
            | "Default index"
            | "CGI settings"
            | "Browse for web root"
            | "Deploy web interface"
            | "Use custom web root",
        ) => "Web content",
        ("Capture", label) if label.starts_with("Digital ") => "Digital capture",
        ("Capture", label) if label.starts_with("Analog ") => "Analog capture",
        ("Video", _) => "Video output",
        (
            "Audio",
            "External audio search paths" | "Autoload external audio" | "Prioritize external audio",
        ) => "External audio",
        ("Audio", _) => "Audio output",
        (
            "Processing",
            "Automatic volume control"
            | "Gain (dB)"
            | "Boost quiet audio"
            | "Normalization level"
            | "Release time",
        ) => "Volume normalization",
        ("Processing", "Enable audio time shift" | "Audio time shift (ms)") => "Audio timing",
        (
            "Processing",
            "Audio filters"
            | "Audio filter"
            | "Filter arguments"
            | "Do not apply filters to stereo"
            | "Compand filter preset",
        ) => "Audio filters",
        ("Processing", "Stereo speakers preset" | "Reset processing defaults") => {
            "Processing presets"
        }
        (
            "Processing",
            "16-bit integer" | "24-bit integer" | "32-bit integer" | "Floating point",
        ) => "Sample formats",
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
        ("Advanced", "Reset settings and playlists on exit") => "Reset",
        (
            "Online video",
            "Preferred video codec"
            | "Preferred audio codec"
            | "Allow high frame rate"
            | "Allow HDR"
            | "Prefer high audio bitrate"
            | "Preferred audio language",
        ) => "Stream preferences",
        (
            "Advanced",
            "Small jump (ms)" | "Medium jump (ms)" | "Large jump (ms)" | "Reset seek distances",
        ) => "Seek distances",
        ("Advanced", "FFmpeg executable" | "Merge streams with FFmpeg") => "FFmpeg",
        ("Advanced", "Minimum playlist duration (minutes)" | "Do not search in folders") => {
            "Playlists"
        }
        ("Advanced", "Show zero hours" | "Show remaining time" | "Show milliseconds") => {
            "Playback time"
        }
        ("Advanced", "Hide pointer in windowed mode" | "Prevent minimize") => "Player window",
        (
            "Advanced",
            "Check for updates automatically"
            | "Install updates automatically on exit"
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

pub(super) fn topic(s: &Setting) -> &str {
    if s.group == "Audio › MPC Audio Renderer" {
        return "MPC Audio Renderer";
    }
    match s.group.split(" › ").next().unwrap_or_default() {
        "Subtitle colors" | "Subtitle font" | "Subtitle outline" | "Subtitle position" => {
            "Subtitle style"
        }
        "Playback" | "Advanced" | "Processing" => section_for(s),
        name => name,
    }
}

impl Settings {
    pub(super) fn topics<'a>(&self, data: &'a Snapshot) -> Vec<(&'a str, usize)> {
        let mut topics = Vec::new();
        if matches!(self.page, Page::Hotkeys | Page::Appearance | Page::Chapters) {
            return topics;
        }
        for s in data.options.iter().filter(|s| s.page == self.page) {
            let name = topic(s);
            if let Some((_, count)) = topics.iter_mut().find(|(n, _)| *n == name) {
                *count += 1;
            } else if !name.is_empty() {
                topics.push((name, 1));
            }
        }
        topics
    }

    pub(super) fn page_heading(&self, t: &Theme, data: &Snapshot, cx: &Context<Self>) -> Div {
        let title = if self.formats_only {
            "Formats"
        } else if self.searching(cx) {
            "Search results"
        } else {
            self.page.name()
        };
        let mut heading = row()
            .gap(px(10.))
            .flex_none()
            .child(div().typeset(Type::PageHeading).child(title));
        if self.searching(cx) {
            return heading;
        }
        if self.page == Page::Hotkeys
            && self.input_group == "Keyboard"
            && !data.shortcuts.is_empty()
        {
            heading = heading.justify_between().child(self.select_bindings(t, cx));
        } else if !self.formats_only && (self.section.is_some() || self.topics(data).len() > 1) {
            let anchor = controls::Trigger::default();
            let name = self.section.as_deref().unwrap_or("All sections");
            heading = heading.justify_between().child(
                button("sections", "Choose section", t)
                    .role(Role::ComboBox)
                    .aria_expanded(self.mode == Mode::Sections)
                    .gap(px(8.))
                    .h(px(34.))
                    .min_w_0()
                    .px(px(10.))
                    .bg(rgb(t.raised))
                    .border_1()
                    .border_color(rgb(t.edge))
                    .aria_value(name.to_owned())
                    .child(icon(
                        if self.section.is_some() {
                            symbol(name)
                        } else {
                            "tracks"
                        },
                        16.,
                        t.accent,
                    ))
                    .child(div().min_w_0().truncate().child(name.to_owned()))
                    .child(icon("chevron-down", 14., t.muted))
                    .child(anchor.measure())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.trigger = anchor.bounds();
                        let data = this.store.read(cx).snapshot();
                        let selected = this
                            .topics(data)
                            .iter()
                            .position(|(name, _)| this.section.as_deref() == Some(*name));
                        this.cursor = Some(selected.map_or(0, |index| index + 1));
                        this.mode = Mode::Sections;
                        this.detail_scroll = ScrollHandle::new();
                        this.detail_scroll.scroll_to_item(this.cursor.unwrap_or(0));
                        w.focus(&this.focus, cx);
                        cx.notify();
                    })),
            );
        }
        heading
    }

    pub(super) fn choose_section(
        &mut self,
        name: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.section = name;
        self.scroll = ScrollHandle::new();
        self.query.update(cx, |q, cx| q.reset(String::new(), cx));
        self.cancel(w, cx);
    }

    pub(super) fn sections(&self, t: &Theme, data: &Snapshot, cx: &Context<Self>) -> Div {
        let topics = self.topics(data);
        let all = std::iter::once(("All sections", topics.iter().map(|(_, count)| count).sum()));
        column()
            .gap(px(4.))
            .children(all.chain(topics).enumerate().map(|(i, (name, count))| {
                let target = (i > 0).then(|| name.to_owned());
                let selected = self.section == target;
                button(("topic", i), name.to_owned(), t)
                    .aria_selected(selected)
                    .role(Role::ListBoxOption)
                    .when(self.cursor == Some(i), |d| {
                        d.bg(rgb(t.accent).opacity(0.15))
                    })
                    .min_h(px(36.))
                    .flex_none()
                    .px(px(10.))
                    .gap(px(10.))
                    .when(selected, |d| d.bg(rgb(t.accent).opacity(0.16)))
                    .child(icon(
                        if i == 0 { "tracks" } else { symbol(name) },
                        18.,
                        t.accent,
                    ))
                    .child(div().flex_1().min_w_0().child(name.to_owned()))
                    .child(editor::support(&count.to_string(), t))
                    .when(selected, |d| d.child(icon("check", 16., t.accent)))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.choose_section(target.clone(), w, cx);
                    }))
            }))
    }
}

fn symbol(name: &str) -> &'static str {
    match name.split(" › ").next().unwrap_or_default() {
        "Mouse" => "mouse",
        "Interface colors" | "Color correction" | "Color management" | "Message appearance" => {
            "appearance"
        }
        "Capture" | "Digital capture" | "Analog capture" => "camera",
        "Web server" | "Web content" => "network",
        "Logo" | "Player" | "Interface" => "window",
        "Frame synchronization" => "clock",
        "Audio" | "Sample formats" | "MPC Audio Renderer" => "waveform",
        "Subtitles" | "Subtitle style" | "Rendering" => "subtitles",
        "Video" | "Presentation" => "video",
        "Internal filters" | "External filters" | "Audio filters" | "Filter priority" => "chip",
        "Reset" => "reset",
        "Torrents" => "magnet",
        "Formats" | "Archive playback" => "folder",
        "Timeline" | "Seek distances" | "Speed and seeking" => "timeline",
        "Control background" | "On-screen display" => "layers",
        "Color mode" | "Color palette" | "Subtitle colors" | "Subtitle opacity" => "appearance",
        "Window and motion" | "Window position" | "Player window" | "Window size" => "window",
        "Fullscreen" | "Aspect ratio and scaling" => "fullscreen",
        "History" | "Timing" | "Audio timing" | "Playback time" => "clock",
        "Repeat and finish" => "repeat",
        "Track" | "Languages and tracks" | "Playlists" => "tracks",
        "Downloads" | "Updates and diagnostics" => "download",
        "Opening files" | "External audio" | "Subtitle files" => "folder",
        "Video output" | "Online video" | "Stream preferences" => "video",
        "Audio output" | "Volume normalization" => "volume",
        "Channel mixing" | "Processing presets" => "waveform",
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
        "Mouse › Press and hold" => {
            Some("Hold the left button during playback to temporarily increase speed.")
        }
        "Mouse › Back button" => Some("The first side button is also called X1."),
        "Mouse › Forward button" => Some("The second side button is also called X2."),
        "Video decoders" | "Audio decoders" => {
            Some("Choose which formats use the built-in decoder.")
        }
        "Source filters" => Some("Use the built-in reader to open these formats and streams."),
        "Archive playback" => Some("Changes apply the next time you open a ZIP or RAR archive."),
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
