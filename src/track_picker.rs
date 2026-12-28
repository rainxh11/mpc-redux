//! The graph owns track IDs. Folder discovery must never block the graph thread.
use super::*;

#[derive(Default)]
pub(super) struct Picker {
    graph: Option<(u64, u32)>,
    next_read: Option<Instant>,
    folder: Option<PathBuf>,
    scan: Option<Task<()>>,
    pub(super) search: Vec<PathBuf>,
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
    pub(super) fn has_graph(&self) -> bool {
        self.graph.is_some()
    }
    pub(super) fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    fn matches(&self, session: &SourceSession, state: &State) -> bool {
        self.graph.is_some_and(|(generation, item)| {
            session.generation == generation && session.track_target(state) == Some(item)
        })
    }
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

fn same_track(before: &[prefs::Track], now: &[prefs::Track], kind: TrackKind, id: i32) -> bool {
    let matches = |t: &&prefs::Track| t.kind == kind && t.id == id;
    let (Some(old), Some(new)) = (before.iter().find(matches), now.iter().find(matches)) else {
        return false;
    };
    old.label == new.label && old.path == new.path
}

impl Player {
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
            && self
                .tracks
                .iter()
                .any(|t| t.kind == kind && t.id == id && t.path.as_deref() == path)
            && same_track(&self.tracks, &engine.tracks(kind), kind, id)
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
            if changed || self.picker.folder.as_deref() != file {
                self.picker.scan = None;
                self.local.clear();
                self.picker.search.clear();
                self.picker.folder = file.map(Path::to_owned);
                dirty = true;
                if let Some(path) = self.picker.folder.clone() {
                    let profile = self.services.engine.subtitle_search();
                    let request = path.clone();
                    let scan = cx
                        .background_executor()
                        .spawn(async move { media::subtitles_for(&request) });
                    self.picker.scan = Some(cx.spawn(async move |weak, cx| {
                        // Publish neighbors immediately. A configured folder may be
                        // a slow network share or a wildcard matching many directories.
                        let current = |this: &Player| {
                            this.panel == Panel::Captions
                                && this.picker.graph == graph
                                && this.picker.folder.as_ref() == Some(&path)
                        };
                        let files = scan.await;
                        if !weak
                            .update(cx, |this, cx| {
                                if !current(this) {
                                    return false;
                                }
                                this.local = files;
                                cx.notify();
                                true
                            })
                            .unwrap_or(false)
                        {
                            return;
                        }
                        let request = path.clone();
                        let found = cx
                            .background_executor()
                            .spawn(async move { profile.find(&request) })
                            .await;
                        let _ = weak.update(cx, |this, cx| {
                            if current(this) {
                                this.picker.search = found;
                                this.picker.scan = None;
                                cx.notify();
                            }
                        });
                    }));
                }
            }
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::{Panel, Picker, SourceSession, State, TrackKind, local_source, prefs, same_track};
    use std::path::Path;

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
        assert!(same_track(&before, &after, kind, 2));
        assert!(!same_track(&before, &after, TrackKind::Audio, 2));
        assert!(!same_track(&before, &[], kind, 2));
        after[0].label = "External  ·  English".to_string();
        assert!(!same_track(&before, &after, kind, 2));
        let mut first = after.clone();
        first[0].path = Some("one/english.srt".into());
        after[0].path = Some("two/english.srt".into());
        assert!(!same_track(&first, &after, kind, 2));
    }
}
