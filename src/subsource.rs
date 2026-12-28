//! On-demand SubSource picker. Only explicit choices can start I/O.
use super::*;
use crate::backend::SubtitleLoad;
use mpc_subsource::{Archive, Client, Error, LANGUAGES, Search, Title};
use std::io::Write;
use tempfile::TempPath;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Step {
    Query,
    Titles,
    Languages,
    Releases,
    Files,
}

impl Step {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Query => "Search SubSource",
            Self::Titles => "Movies and TV seasons",
            Self::Languages => "Choose subtitle language",
            Self::Releases => "Subtitle releases",
            Self::Files => "Choose a file from the ZIP",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Choice {
    Search,
    Title(u64),
    Language(&'static str),
    Page(u32),
    Download(u64),
    File(usize),
}

#[derive(Default)]
pub(super) struct Picker {
    pub(super) query: String,
    pub(super) status: Option<String>,
    target: Option<(u64, u32)>,
    task: Option<Task<()>>,
    client: Option<Client>,
    titles: Vec<Title>,
    movie: u64,
    language: &'static str,
    page: Option<mpc_subsource::Page>,
    archive: Option<Archive>,
}

fn label(title: &Title) -> String {
    let mut name = title.title.clone();
    if let Some(year) = title.release_year {
        name.push_str(&format!(" ({year})"));
    }
    if let Some(season) = title.season {
        name.push_str(&format!(" · Season {season}"));
    }
    name
}

impl Picker {
    pub(super) fn cancel(&mut self) {
        self.task = None;
        self.status = None;
    }

    pub(super) fn rows(&self, step: Step) -> Vec<panels::MenuRow> {
        let mut rows = Vec::new();
        let back = |step| Command::Show(Panel::Online(step));
        let add = |c| Command::Online(c);
        match step {
            Step::Query => {
                rows.push((
                    "settings",
                    "SubSource API key".into(),
                    "Settings · Subtitles".into(),
                    Command::Page(Page::Subtitles),
                ));
            }
            Step::Titles => {
                rows.push((
                    "chevron-left",
                    "Edit search".into(),
                    self.query.clone(),
                    back(Step::Query),
                ));
                for title in &self.titles {
                    let count = title
                        .subtitle_count
                        .map(|n| format!("{n} releases"))
                        .unwrap_or_default();
                    rows.push((
                        "video",
                        label(title),
                        count,
                        add(Choice::Title(title.movie_id)),
                    ));
                }
            }
            Step::Languages => {
                let title = self
                    .titles
                    .iter()
                    .find(|t| t.movie_id == self.movie)
                    .map(label)
                    .unwrap_or_default();
                rows.push((
                    "chevron-left",
                    title,
                    "Choose another title".into(),
                    back(Step::Titles),
                ));
                for &(name, slug) in LANGUAGES {
                    rows.push((
                        "subtitles",
                        name.into(),
                        String::new(),
                        add(Choice::Language(slug)),
                    ));
                }
            }
            Step::Releases => {
                let language = LANGUAGES
                    .iter()
                    .find(|(_, slug)| *slug == self.language)
                    .map_or(self.language, |(name, _)| *name);
                let info = self
                    .page
                    .as_ref()
                    .map(|page| {
                        let p = &page.pagination;
                        format!(
                            "{language} · {} releases · Page {} of {}",
                            p.total,
                            p.page,
                            p.pages.max(1)
                        )
                    })
                    .unwrap_or_else(|| language.to_owned());
                rows.push((
                    "chevron-left",
                    "Change language".into(),
                    info,
                    back(Step::Languages),
                ));
                if let Some(page) = &self.page {
                    let p = &page.pagination;
                    if p.page > 1 {
                        rows.push((
                            "arrow-up",
                            "Previous page".into(),
                            String::new(),
                            add(Choice::Page(p.page - 1)),
                        ));
                    }
                    for release in &page.releases {
                        let title = release
                            .release_info
                            .as_ref()
                            .and_then(|v| v.first())
                            .filter(|s| !s.is_empty())
                            .cloned()
                            .unwrap_or_else(|| format!("Subtitle #{}", release.subtitle_id));
                        let mut info = vec![format!("ZIP #{}", release.subtitle_id)];
                        if let Some(n) = release.files {
                            info.push(if n == 1 {
                                "1 file".into()
                            } else {
                                format!("{n} files")
                            });
                        }
                        if let Some(n) = release.downloads {
                            info.push(format!("{n} downloads"));
                        }
                        if release.hearing_impaired == Some(true) {
                            info.push("SDH".into());
                        }
                        if release.foreign_parts == Some(true) {
                            info.push("Foreign parts only".into());
                        }
                        rows.push((
                            "download",
                            title,
                            info.join(" · "),
                            add(Choice::Download(release.subtitle_id)),
                        ));
                    }
                    if p.page < p.pages {
                        rows.push((
                            "arrow-down",
                            "Next page".into(),
                            String::new(),
                            add(Choice::Page(p.page + 1)),
                        ));
                    }
                }
            }
            Step::Files => {
                rows.push((
                    "chevron-left",
                    "Back to releases".into(),
                    String::new(),
                    back(Step::Releases),
                ));
                if let Some(zip) = &self.archive {
                    for (i, member) in zip.members().iter().enumerate() {
                        rows.push((
                            "subtitles",
                            member.name.clone(),
                            format!("{} KiB", member.size.div_ceil(1024)),
                            add(Choice::File(i)),
                        ));
                    }
                }
            }
        }
        rows
    }
}

enum ResultPage {
    Titles(Vec<Title>),
    Releases(mpc_subsource::Page),
    Files(Archive),
    Selected(TempPath, String),
}

fn message(error: Error) -> String {
    match error {
        Error::Key => "Check your SubSource API key in Settings › Subtitles.".into(),
        Error::RateLimited {
            retry_after: Some(t),
        } => format!(
            "SubSource request limit reached. Try again in {} seconds.",
            t.as_secs().max(1)
        ),
        Error::RateLimited { .. } => "SubSource request limit reached. Try again later.".into(),
        Error::Network(_) => {
            "Could not reach SubSource. Check your connection and try again.".into()
        }
        Error::Json(_) | Error::Rejected => {
            "SubSource could not return results for this request.".into()
        }
        Error::Zip(_) | Error::Read(_) | Error::SizeMismatch => {
            "Could not read this ZIP. Try another release.".into()
        }
        _ => error.to_string(),
    }
}

fn extract(mut zip: Archive, index: usize) -> Result<ResultPage, String> {
    let bytes = zip.read(index).map_err(message)?;
    let name = zip.members()[index].name.clone();
    // Never join archive paths to a local directory. Only the validated suffix
    // is needed by the native subtitle parser.
    let ext = Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|ext| mpc_stream::is_subtitle_extension(ext))
        .ok_or("Unsupported subtitle format.")?;
    let mut file = tempfile::Builder::new()
        .prefix("MPC-REDUX-")
        .suffix(&format!(".{ext}"))
        .tempfile()
        .map_err(|_| "Could not create a temporary subtitle file.")?;
    file.write_all(&bytes)
        .map_err(|_| "Could not write the subtitle file.")?;
    Ok(ResultPage::Selected(file.into_temp_path(), name))
}

impl Player {
    fn subsource_target(&self) -> Option<(u64, u32)> {
        self.session
            .track_target(&self.services.engine.state())
            .map(|id| (self.session.generation, id))
    }

    pub(super) fn start_subsource(&mut self) -> bool {
        let Some(target) = self.subsource_target() else {
            self.track_notice("Open a video before searching SubSource.".into());
            return false;
        };
        let name = if self.selected.is_some() || media::http(&self.source) {
            self.title.clone()
        } else {
            self.services.engine.bar(1)
        };
        self.online = Picker {
            target: Some(target),
            query: suggestion(&name),
            ..Default::default()
        };
        true
    }

    pub(super) fn subsource_choice(
        &mut self,
        choice: Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Panel::Online(step) = self.panel else {
            return;
        };
        if self.online.task.is_some() {
            return;
        }
        if self.subsource_target() != self.online.target || self.online.target.is_none() {
            self.show(Panel::None, w, cx);
            self.show_notice("The video changed. Search again for this video.".into());
            return;
        }
        let mut archive = None;
        match (step, choice) {
            (Step::Query, Choice::Search) => {
                self.online.query = self.link.read(cx).content.trim().to_owned();
                if self.online.query.is_empty() {
                    self.online.status = Some("Enter a movie or series title.".into());
                    return;
                }
                let key = match crate::subsource_key::read() {
                    Ok(Some(key)) => key,
                    Ok(None) => {
                        self.online.status = Some(
                            "Add your API key in Settings › Subtitles › Online subtitles.".into(),
                        );
                        return;
                    }
                    Err(e) => {
                        self.online.status = Some(e);
                        return;
                    }
                };
                let cache = std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .or_else(dirs::cache_dir)
                    .map(|root| root.join(APP_NAME).join("SubSource"));
                let client = match cache {
                    Some(path) => Client::with_cache(&key, path),
                    None => Client::new(&key),
                };
                match client {
                    Ok(client) => self.online.client = Some(client),
                    Err(e) => {
                        self.online.status = Some(message(e));
                        return;
                    }
                }
                self.online.titles.clear();
                self.show(Panel::Online(Step::Titles), w, cx);
            }
            (Step::Titles, Choice::Title(id)) => {
                self.online.movie = id;
                self.show(Panel::Online(Step::Languages), w, cx);
                return;
            }
            (Step::Languages, Choice::Language(slug)) => {
                self.online.language = slug;
                self.online.page = None;
                self.show(Panel::Online(Step::Releases), w, cx);
            }
            (Step::Releases, Choice::Page(_)) => {}
            (Step::Releases, Choice::Download(_)) => {
                self.online.archive = None;
                self.show(Panel::Online(Step::Files), w, cx);
            }
            (Step::Files, Choice::File(_)) => archive = self.online.archive.take(),
            _ => return,
        }
        let Some(client) = self.online.client.clone() else {
            return;
        };
        let movie = self.online.movie;
        let language = self.online.language;
        let query = self.online.query.clone();
        self.online.status = Some(
            match choice {
                Choice::Download(_) => "Opening subtitle ZIP…",
                Choice::File(_) => "Loading subtitle…",
                _ => "Searching SubSource…",
            }
            .into(),
        );
        let job = cx.background_executor().spawn(async move {
            if let (Choice::File(i), Some(zip)) = (choice, archive) {
                return extract(zip, i);
            }
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "Could not start SubSource.")?
                .block_on(async {
                    match choice {
                        Choice::Search => client
                            .search(Search::from_title(&query))
                            .await
                            .map(ResultPage::Titles),
                        Choice::Language(_) | Choice::Page(_) => {
                            let page = if let Choice::Page(n) = choice { n } else { 1 };
                            client
                                .subtitles(movie, Some(language), page)
                                .await
                                .map(ResultPage::Releases)
                        }
                        Choice::Download(id) => client.download(id).await.map(ResultPage::Files),
                        _ => Err(Error::InvalidSelection),
                    }
                    .map_err(message)
                })
        });
        self.online.task = Some(cx.spawn_in(w, async move |weak, cx| {
            let result = job.await;
            let _ = cx.update(|w, cx| {
                weak.update(cx, |this, cx| {
                    this.online.cancel();
                    let Some((generation, id)) = this.online.target else {
                        return;
                    };
                    if this.subsource_target() != Some((generation, id)) {
                        this.show(Panel::None, w, cx);
                        this.show_notice("The video changed. Search again for this video.".into());
                    } else {
                        this.finish_subsource(id, result, w, cx);
                    }
                    cx.notify();
                })
            });
        }));
    }

    fn finish_subsource(
        &mut self,
        id: u32,
        result: Result<ResultPage, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Err(e) => self.online.status = Some(e),
            Ok(ResultPage::Titles(titles)) => {
                if titles.is_empty() {
                    self.online.status = Some("No titles found. Try a shorter title.".into());
                }
                self.online.titles = titles;
            }
            Ok(ResultPage::Releases(page)) => {
                if page.releases.is_empty() {
                    self.online.status = Some("No releases in this language.".into());
                }
                self.online.page = Some(page);
                self.menu_keys = Default::default();
            }
            Ok(ResultPage::Files(zip)) => self.online.archive = Some(zip),
            Ok(ResultPage::Selected(path, name)) => {
                let result =
                    self.services
                        .engine
                        .subtitle(id, &path.to_string_lossy(), &name, &self.title);
                if self.subsource_target() != self.online.target {
                    return;
                }
                match result {
                    SubtitleLoad::Selected => {
                        self.session.online_subtitles.push(path);
                        self.stop_subtitle_job();
                        self.show(Panel::None, w, cx);
                        self.show_notice(format!("Subtitles loaded · {name}"));
                        if self.services.prefs.read(cx).is_open(cx) {
                            self.refresh(false, cx);
                        }
                    }
                    SubtitleLoad::Failed => {
                        self.online.status =
                            Some("Could not load this subtitle. Try another release.".into())
                    }
                    SubtitleLoad::Stale => self.show(Panel::None, w, cx),
                }
            }
        }
    }
}

fn suggestion(name: &str) -> String {
    if name.contains("://") || name.starts_with("magnet:") {
        return String::new();
    }
    let name = name.split(['?', '#']).next().unwrap_or_default();
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    stem.replace(['.', '_'], " ").trim().to_owned()
}
