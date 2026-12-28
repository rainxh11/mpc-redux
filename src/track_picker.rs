//! The graph owns track IDs. Folder discovery must never block the graph thread.
use super::*;
use crate::backend::{AudioLoad, SubtitleLoad, SubtitleSearch};
use std::time::SystemTime;

#[derive(Default)]
pub(super) struct Picker {
    graph: Option<(u64, u32)>,
    next_read: Option<Instant>,
    folder: Option<PathBuf>,
    neighbors: Option<Task<()>>,
    watch: Option<(Instant, SystemTime)>,
    profile: Option<SubtitleSearch>,
    search_task: Option<Task<()>>,
    show_progress: bool,
    pub(super) search: Vec<PathBuf>,
    pub(super) error: Option<String>,
}

pub(super) struct AudioReport {
    // This also covers duplicates. Only the graph can say which track is active.
    pub attached: bool,
    pub notice: Option<String>,
}

pub(super) fn audio_report(files: &[PathBuf], results: &[AudioLoad]) -> Option<AudioReport> {
    if files.is_empty() || files.len() != results.len() {
        return None;
    }
    let mut failed = 0;
    let mut inactive = 0;
    let mut already = 0;
    let mut problem = None;
    let mut duplicate = None;
    for (file, result) in files.iter().zip(results) {
        match result {
            // Even a partial result belongs to the previous video.
            AudioLoad::Stale => return None,
            AudioLoad::Selected => continue,
            AudioLoad::AlreadyAttached => {
                already += 1;
                duplicate = file.file_name();
                continue;
            }
            AudioLoad::NotSelected => inactive += 1,
            AudioLoad::Failed => failed += 1,
        }
        problem = file.file_name();
    }
    let total = files.len();
    // Give one affected leaf name, never a directory or a list of paths.
    let name = match (failed + inactive, already) {
        (1, _) => problem,
        (0, 1) => duplicate,
        _ => None,
    }
    .map(|s| format!("“{}”", s.to_string_lossy()));
    let mut messages = Vec::new();
    if failed > 0 {
        messages.push(match (total, &name) {
            (1, Some(file)) => format!("Could not load audio file {file}."),
            (_, Some(file)) => format!("Could not load {failed} of {total} audio files ({file})."),
            _ => format!("Could not load {failed} of {total} audio files."),
        });
    }
    if inactive > 0 {
        messages.push(match (total, &name) {
            (1, Some(file)) => format!("Audio attached. Could not switch to {file}."),
            (_, Some(file)) => format!("Could not switch to the attached file {file}."),
            _ if inactive == 1 => "Could not select one attached track.".to_owned(),
            _ => format!("Could not select {inactive} attached tracks."),
        });
    }
    if already > 0 {
        messages.push(if total == 1 {
            "Audio already attached.".to_owned()
        } else {
            format!("{already} already attached.")
        });
    }
    if already > 0 && failed + inactive == 0 {
        // Keep the guidance visible even when the filename is long.
        messages.push(match name {
            Some(track) => format!("In the list below, choose {track}."),
            None => "Choose a track below.".to_owned(),
        });
    }
    Some(AudioReport {
        attached: failed < total,
        notice: (!messages.is_empty()).then(|| messages.join(" ")),
    })
}

pub(super) struct SubtitleReport {
    pub loaded: bool,
    pub notice: Option<String>,
    pub torrents: Vec<(usize, PathBuf)>,
}

// Keep successful torrent associations private until the entire operation
// finishes on the same graph, including all batches queued during opening.
pub(super) fn subtitle_report(
    files: impl IntoIterator<Item = (PathBuf, Option<usize>)>,
    entries: &[Entry],
    video: Option<usize>,
    mut current: impl FnMut() -> bool,
    mut attach: impl FnMut(&Path, &str, &str) -> SubtitleLoad,
) -> Option<SubtitleReport> {
    let mut total = 0;
    let mut failed = 0;
    let mut first = String::new();
    let mut torrents = Vec::new();
    for (path, id) in files {
        if !current() {
            return None;
        }
        let (original, movie) = id.map_or(("", ""), |id| torrent_track_names(entries, id, video));
        let result = attach(&path, original, movie);
        if !current() {
            return None;
        }
        total += 1;
        match result {
            SubtitleLoad::Stale => return None,
            SubtitleLoad::Selected => {
                if let Some(id) = id {
                    torrents.push((id, path));
                }
            }
            SubtitleLoad::Failed => {
                failed += 1;
                if failed == 1 {
                    first = match id {
                        None => path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        Some(_) if original.is_empty() => "the downloaded file".into(),
                        Some(_) => original.to_owned(),
                    };
                }
            }
        }
    }
    let notice = match (failed, total) {
        (0, _) => None,
        (_, 1) => Some(format!("Could not load subtitles from {first}.")),
        _ => Some(format!(
            "Could not load {failed} of {total} subtitle files ({first})."
        )),
    };
    Some(SubtitleReport {
        loaded: total > failed,
        notice,
        torrents,
    })
}

impl SourceSession {
    pub(super) fn can_load_subtitle(&self, state: &State, controls: &TrackControls) -> bool {
        self.opening != Opening::Idle
            || (self.track_target(state).is_some() && controls.can_load_subtitle != 0)
    }
}

impl Panel {
    pub(super) fn track_kind(self) -> Option<TrackKind> {
        match self {
            Self::Captions => Some(TrackKind::Subtitle),
            Self::Audio => Some(TrackKind::Audio),
            _ => None,
        }
    }
}

impl Picker {
    // Only the native graph knows which stream survived a failed switch.
    // Keep the chooser open and never check the requested row speculatively.
    pub(super) fn selection_result(
        &mut self,
        result: Result<(), String>,
        rows: &mut Vec<prefs::Track>,
        read_actual: impl FnOnce() -> Vec<prefs::Track>,
    ) -> bool {
        self.error = result.err();
        if self.error.is_some() {
            *rows = read_actual();
            return false;
        }
        true
    }

    pub(super) fn has_graph(&self) -> bool {
        self.graph.is_some()
    }
    pub(super) fn scanning(&self) -> bool {
        self.show_progress
    }

    pub(super) fn can_refresh(&self) -> bool {
        self.folder.is_some()
    }

    fn finish_scan(&mut self) -> bool {
        self.neighbors.is_none()
            && self.search_task.is_none()
            && std::mem::take(&mut self.show_progress)
    }

    fn matches(&self, session: &SourceSession, state: &State) -> bool {
        self.graph.is_some_and(|(generation, item)| {
            session.generation == generation && session.track_target(state) == Some(item)
        })
    }
}

fn directory(video: &Path) -> &Path {
    video
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

// Only poll fixed drives. Resolve directory junctions on the worker before
// checking the drive type so mapped shares and redirected folders stay manual.
fn fixed_drive(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let Ok(resolved) = std::fs::canonicalize(path) else {
        return false;
    };
    let Some(Component::Prefix(prefix)) = resolved.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a NUL-terminated UTF-16 drive root.
    unsafe { GetDriveTypeW(root.as_ptr()) == 3 } // DRIVE_FIXED
}

fn neighbors(
    video: &Path,
    previous: Option<SystemTime>,
) -> (Option<SystemTime>, Option<Vec<PathBuf>>) {
    let parent = directory(video);
    // Read before listing so a concurrent arrival is caught on the next check.
    let stamp = std::fs::metadata(parent).and_then(|m| m.modified()).ok();
    if previous.is_some() && (stamp == previous || stamp.is_none()) {
        return (stamp, None);
    }
    let watch = stamp.filter(|_| previous.is_some() || fixed_drive(parent));
    (watch, Some(media::subtitles_for(video)))
}

// The native profile can include ".". Do not resurrect deleted neighbors
// from a cached search when only the video directory has been refreshed.
fn exclude_neighbors(video: &Path, found: &mut Vec<PathBuf>) {
    let parent = media::subtitle_key(directory(video));
    found.retain(|p| !media::is_subtitle(p) || media::subtitle_key(directory(p)) != parent);
}

fn local_source<'a>(source: &'a str, saved: Option<&'a Path>, streaming: bool) -> Option<&'a Path> {
    if let Some(file) = saved {
        return Some(file);
    }
    if source.is_empty()
        || source.contains("://")
        || media::is_torrent(source)
        || (streaming && !media::is_archive(source))
    {
        return None;
    }
    Some(Path::new(source))
}

fn same_track(
    before: &[prefs::Track],
    now: &[prefs::Track],
    kind: TrackKind,
    id: i32,
    path: Option<&Path>,
) -> bool {
    let matches = |t: &&prefs::Track| t.kind == kind && t.id == id;
    let (Some(old), Some(new)) = (before.iter().find(matches), now.iter().find(matches)) else {
        return false;
    };
    // The clicked row can predate the latest picker snapshot, and the graph
    // can reuse a stream ID for another file with the same leaf name.
    old.path.as_deref() == path && old.label == new.label && old.path == new.path
}

impl Player {
    pub(super) fn track_notice(&mut self, message: String) {
        if self.panel.track_kind().is_some() {
            self.picker.error = Some(message);
        } else {
            self.show_notice(message);
        }
    }

    pub(super) fn valid_sidecar(&self, path: &Path) -> bool {
        self.panel == Panel::Captions
            && self
                .local
                .iter()
                .chain(&self.picker.search)
                .any(|p| p == path)
            && self.picker.folder.as_deref()
                == local_source(&self.source, self.saved.as_deref(), self.selected.is_some())
            && (self
                .picker
                .matches(&self.session, &self.services.engine.state())
                || (!self.picker.has_graph() && self.session.opening != Opening::Idle))
    }

    pub(super) fn valid_track_choice(&self, kind: TrackKind, id: i32, path: Option<&Path>) -> bool {
        let engine = &self.services.engine;
        self.panel.track_kind() == Some(kind)
            && self.picker.matches(&self.session, &engine.state())
            && same_track(&self.tracks, &engine.tracks(kind), kind, id, path)
    }

    pub(super) fn refresh_picker(&mut self, force: bool, cx: &mut Context<Self>) -> bool {
        let Some(kind) = self.panel.track_kind() else {
            return false;
        };
        let graph = self
            .session
            .track_target(&self.state)
            .map(|id| (self.session.generation, id));
        let changed = self.picker.graph != graph;
        let now = Instant::now();
        if !force && !changed && self.picker.next_read.is_some_and(|next| next > now) {
            return false;
        }
        self.picker.next_read = Some(now + Duration::from_millis(350));
        self.picker.graph = graph;
        let rows = if graph.is_some() {
            self.services.engine.tracks(kind)
        } else {
            Vec::new()
        };
        let mut dirty = self.tracks != rows;
        if dirty {
            self.tracks = rows;
        }
        if kind == TrackKind::Subtitle {
            let file = local_source(&self.source, self.saved.as_deref(), self.selected.is_some());
            if self.picker.folder.as_deref() != file {
                self.local.clear();
                self.picker = Picker {
                    graph,
                    next_read: self.picker.next_read,
                    folder: file.map(Path::to_owned),
                    ..Default::default()
                };
                dirty = true;
            }
            dirty |= self.scan_subtitles(force || changed, cx);
        }
        dirty
    }

    pub(super) fn rescan_subtitles(&mut self, cx: &mut Context<Self>) {
        if self.panel == Panel::Captions && self.refresh_picker(true, cx) {
            cx.notify();
        }
    }

    fn scan_subtitles(&mut self, force: bool, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.picker.folder.as_ref() else {
            return false;
        };
        let profile = self.services.engine.subtitle_search();
        let first = self.picker.profile.is_none();
        let full = first || force;
        let due = self
            .picker
            .watch
            .is_some_and(|(next, _)| next <= Instant::now());
        // File results depend on the source path and profile, not on whether
        // the graph has finished opening. Keep both jobs independent.
        if self.picker.neighbors.is_none() && (full || due) {
            let path = path.clone();
            let request = path.clone();
            let previous = if full {
                None
            } else {
                self.picker.watch.map(|(_, stamp)| stamp)
            };
            let scan = cx
                .background_executor()
                .spawn(async move { neighbors(&request, previous) });
            self.picker.neighbors = Some(cx.spawn(async move |weak, cx| {
                let (stamp, files) = scan.await;
                let _ = weak.update(cx, |this, cx| {
                    if this.panel != Panel::Captions || this.picker.folder.as_ref() != Some(&path) {
                        return;
                    }
                    this.picker.neighbors = None;
                    this.picker.watch =
                        stamp.map(|stamp| (Instant::now() + Duration::from_secs(2), stamp));
                    let mut dirty = this.picker.finish_scan();
                    if let Some(files) = files
                        && files != this.local
                    {
                        this.local = files;
                        dirty = true;
                    }
                    if dirty {
                        cx.notify();
                    }
                });
            }));
        }
        // Snapshot comparison is in-memory. Only a profile change or an
        // explicit scan enumerates configured paths (including UNC shares).
        if self.picker.profile.as_ref() != Some(&profile)
            || (force && self.picker.search_task.is_none())
        {
            self.picker.profile = Some(profile.clone());
            let path = path.clone();
            let request = path.clone();
            let scan = cx.background_executor().spawn(async move {
                let mut found = profile.find(&request);
                exclude_neighbors(&request, &mut found);
                found
            });
            // Dropping a previous task on profile change cancels publication
            // of its results even if native enumeration is still finishing.
            self.picker.search_task = Some(cx.spawn(async move |weak, cx| {
                let found = scan.await;
                let _ = weak.update(cx, |this, cx| {
                    if this.panel != Panel::Captions || this.picker.folder.as_ref() != Some(&path) {
                        return;
                    }
                    this.picker.search_task = None;
                    let dirty = this.picker.finish_scan();
                    if dirty || this.picker.search != found {
                        this.picker.search = found;
                        cx.notify();
                    }
                });
            }));
        }
        let show = full && !self.picker.show_progress;
        self.picker.show_progress |= full;
        show
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AudioLoad, CaptionBatch, Entry, EntryKind, Opening, Panel, Picker, SourceSession, State,
        SubtitleLoad, TrackControls, TrackKind, audio_report, exclude_neighbors, local_source,
        neighbors, prefs, same_track, subtitle_report,
    };
    use std::{fs, path::Path, time::SystemTime};

    #[test]
    fn subtitle_load_partial_failure_reports_a_single_leaf_and_continues() {
        let files = CaptionBatch::Local(
            ["private/bad.srt", "good.srt", "other.srt"]
                .map(Into::into)
                .into(),
        );
        let report = subtitle_report(
            files.files(false),
            &[],
            None,
            || true,
            |path, _, _| {
                if path == Path::new("good.srt") {
                    SubtitleLoad::Selected
                } else {
                    SubtitleLoad::Failed
                }
            },
        )
        .unwrap();
        assert!(report.loaded);
        assert_eq!(
            report.notice.as_deref(),
            Some("Could not load 2 of 3 subtitle files (bad.srt).")
        );
    }

    #[test]
    fn subtitle_load_uses_original_torrent_name_and_records_only_success() {
        let entries = [Entry {
            id: 9,
            name: "folder/film.fr.srt".into(),
            kind: EntryKind::Subtitle,
            bytes: 7,
        }];
        for success in [false, true] {
            let files = CaptionBatch::Torrent("private/cache.srt".into(), 9);
            let report = subtitle_report(
                files.files(false),
                &entries,
                None,
                || true,
                |_, original, _| {
                    assert_eq!(original, "film.fr.srt");
                    if success {
                        SubtitleLoad::Selected
                    } else {
                        SubtitleLoad::Failed
                    }
                },
            )
            .unwrap();
            assert_eq!(report.loaded, success);
            if success {
                assert_eq!(report.torrents, [(9, "private/cache.srt".into())]);
                assert!(report.notice.is_none());
            } else {
                assert!(report.torrents.is_empty());
                assert_eq!(
                    report.notice.as_deref(),
                    Some("Could not load subtitles from film.fr.srt.")
                );
            }
        }
    }

    #[test]
    fn subtitle_load_stops_all_batches_on_stale_result_or_item_change() {
        for stale in [true, false] {
            let batches = [
                CaptionBatch::Local(vec!["a.srt".into(), "b.srt".into()]),
                CaptionBatch::Local(vec!["c.srt".into()]),
                CaptionBatch::Local(vec!["d.srt".into()]),
            ];
            let mut attempted = Vec::new();
            let current = std::cell::Cell::new(true);
            let result = subtitle_report(
                batches.into_iter().flat_map(|b| b.files(true)),
                &[],
                None,
                || current.get(),
                |path, _, _| {
                    attempted.push(path.to_owned());
                    if attempted.len() == 1 {
                        SubtitleLoad::Failed
                    } else if stale {
                        SubtitleLoad::Stale
                    } else {
                        current.set(false);
                        SubtitleLoad::Selected
                    }
                },
            );
            assert!(result.is_none());
            assert_eq!(attempted, [Path::new("a.srt"), Path::new("c.srt")]);
        }
    }

    #[test]
    fn audio_load_distinguishes_rejection_activation_failure_and_duplicates() {
        use AudioLoad::*;
        let files = [r"\\server\private\Français.flac".into()];
        let selected = audio_report(&files, &[Selected]).unwrap();
        assert!(selected.attached);
        assert!(selected.notice.is_none());
        for (status, attached, message) in [
            (Failed, false, "Could not load audio file “Français.flac”."),
            (
                NotSelected,
                true,
                "Audio attached. Could not switch to “Français.flac”.",
            ),
            (
                AlreadyAttached,
                true,
                "Audio already attached. In the list below, choose “Français.flac”.",
            ),
        ] {
            let report = audio_report(&files, &[status]).unwrap();
            assert_eq!(report.attached, attached);
            assert_eq!(report.notice.as_deref(), Some(message));
        }
    }

    #[test]
    fn mixed_audio_load_counts_each_outcome_and_names_only_the_single_problem() {
        use AudioLoad::*;
        let files = ["one/a.wav", "two/b.wav", "three/c.wav", "four/d.wav"].map(Into::into);
        let report =
            audio_report(&files, &[Selected, Failed, NotSelected, AlreadyAttached]).unwrap();
        assert!(report.attached);
        assert_eq!(
            report.notice.as_deref(),
            Some(
                "Could not load 1 of 4 audio files. Could not select one attached track. 1 already attached."
            )
        );
        let report = audio_report(&files, &[Selected, AlreadyAttached, Failed, Selected]).unwrap();
        assert_eq!(
            report.notice.as_deref(),
            Some("Could not load 1 of 4 audio files (“c.wav”). 1 already attached.")
        );
        let report = audio_report(&files, &[Selected, NotSelected, Selected, Selected]).unwrap();
        assert_eq!(
            report.notice.as_deref(),
            Some("Could not switch to the attached file “b.wav”.")
        );
    }

    #[test]
    fn stale_audio_load_discards_even_partial_success_and_errors() {
        use AudioLoad::*;
        let files = ["a.wav", "b.wav", "c.wav"].map(Into::into);
        for results in [
            [Selected, Stale, Failed],
            [NotSelected, AlreadyAttached, Stale],
            [Stale, Stale, Stale],
        ] {
            assert!(audio_report(&files, &results).is_none());
        }
        assert!(audio_report(&files, &[Selected]).is_none());
        assert!(audio_report(&[], &[]).is_none());
    }

    #[test]
    fn failed_switch_reports_the_backend_message_and_shows_only_native_selection() {
        for kind in [TrackKind::Audio, TrackKind::Subtitle] {
            let mut picker = Picker::default();
            let mut rows = [1, 2, 3]
                .map(|id| prefs::Track {
                    kind,
                    id,
                    label: format!("Track {id}"),
                    selected: id == 1,
                    path: None,
                })
                .to_vec();
            // A switch aimed at row 2 failed while the native graph moved to row 3.
            let mut actual = rows.clone();
            actual[0].selected = false;
            actual[2].selected = true;
            let error = "The renderer could not switch tracks.";
            assert!(!picker.selection_result(Err(error.into()), &mut rows, || actual.clone()));
            assert_eq!(picker.error.as_deref(), Some(error));
            assert_eq!(rows, actual);

            // A successful retry can dismiss the picker. It must not synthesize a check mark.
            assert!(picker.selection_result(Ok(()), &mut rows, || unreachable!()));
            assert!(picker.error.is_none());
            assert_eq!(rows, actual);
        }
    }

    #[test]
    fn failed_subtitle_off_drops_stale_rows_if_the_graph_disappears() {
        let mut picker = Picker::default();
        let mut rows = vec![prefs::Track {
            kind: TrackKind::Subtitle,
            id: -1,
            label: "Off".into(),
            selected: false,
            path: None,
        }];
        assert!(!picker.selection_result(
            Err("Could not turn subtitles off.".into()),
            &mut rows,
            Vec::new
        ));
        assert!(rows.is_empty());
        assert_eq!(
            picker.error.as_deref(),
            Some("Could not turn subtitles off.")
        );
    }

    #[test]
    fn subtitle_load_uses_the_graph_command_state_but_allows_queuing_while_opening() {
        let mut session = SourceSession::default();
        let mut state = State::default();
        let mut controls = TrackControls {
            can_load_subtitle: 1,
            ..Default::default()
        };
        assert!(!session.can_load_subtitle(&state, &controls));
        state.load = 2;
        assert!(session.can_load_subtitle(&state, &controls));
        controls.can_load_subtitle = 0;
        assert!(!session.can_load_subtitle(&state, &controls));
        session.opening = Opening::Waiting(4);
        assert!(session.can_load_subtitle(&state, &controls));
        state.load = 1;
        assert!(session.can_load_subtitle(&state, &controls));
    }

    #[test]
    fn unchanged_directory_skips_listing_and_changed_directory_adds_and_removes_neighbors() {
        let folder = tempfile::tempdir().unwrap();
        let video = folder.path().join("film.mkv");
        let subtitle = video.with_extension("fr.srt");
        fs::write(&subtitle, "caption").unwrap();
        // Simulate the previous observation without relying on filesystem timestamp granularity.
        let stale = Some(SystemTime::UNIX_EPOCH);
        let (stamp, files) = neighbors(&video, stale);
        assert_eq!(files.unwrap(), [subtitle.clone()]);
        assert!(stamp.is_some());
        assert_eq!(neighbors(&video, stamp), (stamp, None));
        fs::remove_file(subtitle).unwrap();
        assert!(neighbors(&video, stale).1.unwrap().is_empty());
    }

    #[test]
    fn cached_search_does_not_restore_deleted_neighbors_or_drop_other_directories() {
        let mut found = vec![
            "movies/film.en.srt".into(),
            "movies/subs/film.en.srt".into(),
            "movies/film.other".into(),
        ];
        exclude_neighbors(Path::new("Movies/film.mkv"), &mut found);
        assert_eq!(
            found,
            [
                Path::new("movies/subs/film.en.srt"),
                Path::new("movies/film.other")
            ]
        );
    }

    #[test]
    fn only_real_media_paths_are_scanned_for_neighboring_subtitles() {
        for remote in [
            "magnet:?xt=urn:btih:abc",
            "test.torrent",
            "https://video.example/file",
            "http://127.0.0.1:9876/stream",
            "",
        ] {
            assert_eq!(local_source(remote, None, false), None);
            assert_eq!(local_source(remote, None, true), None);
        }
        let saved = Path::new("downloads/feature.mkv");
        assert_eq!(
            local_source("https://video.example/file", Some(saved), true),
            Some(saved)
        );
        for local in ["feature.mkv", "D:/movies/test.mp4", "réel.mkv"] {
            assert_eq!(local_source(local, None, false), Some(Path::new(local)));
        }
        for archive in ["movie.rar", "box.ZIP", "show.r00"] {
            assert_eq!(local_source(archive, None, true), Some(Path::new(archive)));
        }
        assert_eq!(Panel::Audio.track_kind(), Some(TrackKind::Audio));
        assert_eq!(Panel::Captions.track_kind(), Some(TrackKind::Subtitle));
        assert_eq!(Panel::Files.track_kind(), None);
    }

    #[test]
    fn choice_must_belong_to_the_same_session_and_native_graph() {
        let mut s = SourceSession::default();
        let mut state = State {
            load: 2,
            playlist_id: 7,
            ..Default::default()
        };
        let mut picker = Picker::default();
        assert!(!picker.matches(&s, &state));
        picker.graph = Some((s.generation, 7));
        assert!(picker.matches(&s, &state));
        state.playlist_id = 8;
        assert!(!picker.matches(&s, &state));
        state.playlist_id = 7;
        state.load = 1;
        assert!(!picker.matches(&s, &state));
        state.load = 2;
        s.reset();
        assert!(!picker.matches(&s, &state));
    }

    #[test]
    fn a_keyboard_toggle_is_safe_but_reusing_an_ordinal_for_another_source_is_not() {
        let kind = TrackKind::Subtitle;
        let before = [prefs::Track {
            kind,
            id: 2,
            label: "Embedded  ·  English".to_string(),
            selected: true,
            path: None,
        }];
        let mut after = before.clone();
        after[0].selected = false;
        assert!(same_track(&before, &after, kind, 2, None));
        assert!(!same_track(&before, &after, TrackKind::Audio, 2, None));
        assert!(!same_track(&before, &[], kind, 2, None));
        after[0].label = "External  ·  English".to_string();
        assert!(!same_track(&before, &after, kind, 2, None));
        let mut first = after.clone();
        first[0].path = Some("one/english.srt".into());
        after[0].path = Some("two/english.srt".into());
        assert!(!same_track(
            &first,
            &after,
            kind,
            2,
            first[0].path.as_deref()
        ));
    }

    #[test]
    fn external_audio_requires_the_clicked_folder_in_both_picker_and_live_graph() {
        let kind = TrackKind::Audio;
        let first = [prefs::Track {
            kind,
            id: 4,
            label: "dub.wav".into(),
            selected: false,
            path: Some("one/dub.wav".into()),
        }];
        let clicked = first[0].path.as_deref();
        let mut second = first.clone();
        second[0].selected = true;
        assert!(same_track(&first, &second, kind, 4, clicked));
        assert!(!same_track(&first, &second, kind, 4, None));
        second[0].path = Some("two/dub.wav".into());
        assert!(!same_track(&first, &second, kind, 4, clicked));
        assert!(!same_track(&second, &second, kind, 4, clicked));
    }
}
