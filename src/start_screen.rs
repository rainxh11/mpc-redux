//! Idle player surface. Keep the existing centered layout without history.
use super::{
    panels::{button, icon},
    *,
};
use crate::recent::leaf;
use mpc_typography::{Type, Typeset};

fn presentation(item: &sessions::Item) -> (&str, String, &str) {
    let path = item.path.as_str();
    let member = item.title.trim();
    let member = (!member.is_empty() && !member.contains("://")).then(|| leaf(member));
    if path.starts_with("magnet:") {
        (
            "magnet",
            member.unwrap_or("Magnet link").to_owned(),
            "Magnet link",
        )
    } else if media::is_archive(path) || media::is_torrent(path) {
        (
            if media::is_torrent(path) {
                "magnet"
            } else {
                "folder"
            },
            member.unwrap_or_else(|| leaf(path)).to_owned(),
            leaf(path),
        )
    } else if media::http(path) {
        let host = path
            .split_once("://")
            .and_then(|(_, rest)| rest.split('/').next())
            .unwrap_or("");
        let file = leaf(path.split_once('?').map_or(path, |(path, _)| path));
        let name = member
            .filter(|s| s.contains('.') && !s.contains('?'))
            .unwrap_or(file);
        // Decode the display label only. The source retains its original escapes.
        let decoded = percent_encoding::percent_decode_str(name).decode_utf8_lossy();
        (
            "link",
            decoded.chars().filter(|c| !c.is_control()).collect(),
            host,
        )
    } else {
        (
            "video",
            leaf(path).to_owned(),
            path.rsplit_once(['/', '\\']).map_or("", |(dir, _)| dir),
        )
    }
}

fn play_row(
    snapshot: &sessions::Snapshot,
    index: usize,
    t: &Theme,
    cx: &Context<Player>,
) -> Stateful<Div> {
    let item = &snapshot.history[index];
    let (symbol, name, detail) = presentation(item);
    let last = index == 0;
    let revision = snapshot.revision;
    let accent = rgb(t.accent);
    let hover = rgb(t.raised);
    div()
        .id(("start-recent", index))
        .role(Role::Button)
        .aria_label(format!("Play {name} · {detail}"))
        .tab_index(0)
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(if last { 12. } else { 7. }))
        .rounded(px(10.))
        .border_1()
        .border_color(transparent_black())
        .cursor_pointer()
        .when(last, |row| row.bg(rgb(t.panel)).border_color(rgb(t.edge)))
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.border_color(accent))
        .child(if last {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(40.))
                .rounded_full()
                .bg(accent)
                .child(icon("play", t.on_accent, 21.))
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(22.))
                .child(icon(symbol, t.muted, 18.))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .when(last, |el| {
                    el.child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .truncate()
                            .child(if detail.is_empty() {
                                "Last opened".to_owned()
                            } else {
                                format!("Last opened · {detail}")
                            }),
                    )
                })
                .child(
                    div()
                        .typeset(if last {
                            Type::WindowTitle
                        } else {
                            Type::Button
                        })
                        .truncate()
                        .child(name),
                )
                .when(!last && !detail.is_empty(), |el| {
                    el.child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .truncate()
                            .child(detail.to_owned()),
                    )
                }),
        )
        .when(!item.position.is_empty(), |el| {
            el.child(
                div()
                    .flex_none()
                    .typeset(Type::ChapterTime)
                    .text_color(rgb(t.muted))
                    .child(item.position.clone()),
            )
        })
        .on_click(cx.listener(move |player, _, _, cx| {
            cx.stop_propagation();
            let Some(snapshot) = player
                .start_snapshot
                .as_ref()
                .filter(|s| s.revision == revision)
            else {
                return;
            };
            if let Err(message) = sessions::change(
                snapshot,
                sessions::Action::Play(sessions::Tab::History, index),
            ) {
                player.start_snapshot = None;
                player.show_notice(message);
                cx.notify();
            }
        }))
}

impl Player {
    pub(super) fn empty(&mut self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let size = w.viewport_size();
        let narrow = size.width < px(490.);
        let idle = self.state.load == 0 && self.session.opening == Opening::Idle;
        let snapshot = idle
            .then(|| {
                self.start_snapshot
                    .get_or_insert_with(sessions::start_screen)
            })
            .filter(|s| !s.history.is_empty());
        let recents = snapshot.is_some();
        let compact = recents && size.height < px(430.);
        let short = size.height < px(if recents { 490. } else { 330. });
        let logo_size = if recents && size.height < px(610.) {
            60.
        } else if recents {
            80.
        } else {
            100.
        };
        let mut content =
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(if recents { 12. } else { 16. }))
                .when(!recents, |el| el.justify_center())
                .when_some(self.logo.as_ref().filter(|_| !short), |el, logo| {
                    el.child(
                        img(logo.clone())
                            .size(px(logo_size))
                            .flex_none()
                            .object_fit(ObjectFit::Contain),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.))
                        .child(div().typeset(Type::PageHeading).child("Open media"))
                        .child(div().typeset(Type::Label).text_color(rgb(t.muted)).child(
                            if narrow {
                                "Drop a video, ZIP, RAR or torrent"
                            } else {
                                "Drop a video, ZIP, RAR or torrent, or paste a link"
                            },
                        )),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(button(
                            cx,
                            "open-file",
                            "folder",
                            "Open file",
                            Command::File(false),
                            t,
                            true,
                        ))
                        .child(button(
                            cx,
                            "open-link",
                            "magnet",
                            if narrow { "Link" } else { "Magnet or URL" },
                            Command::Show(Panel::Link),
                            t,
                            false,
                        )),
                );
        if let Some(snapshot) = snapshot {
            let mut section = div()
                .w((size.width - px(32.)).min(px(520.)))
                .mt(px(6.))
                .flex()
                .flex_col()
                .when(!compact, |s| s.flex_1().min_h_0())
                .when(compact, |s| s.flex_none())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(!compact, |el| {
                    el.on_scroll(|_, _, cx| cx.stop_propagation())
                })
                .child(play_row(snapshot, 0, t, cx));
            if snapshot.history.len() > 1 {
                section = section
                    .child(
                        div()
                            .flex_none()
                            .mt(px(16.))
                            .mb(px(6.))
                            .px(px(4.))
                            .typeset(Type::GroupHeading)
                            .child("Recent files"),
                    )
                    .child(
                        div()
                            .id("start-recent-list")
                            .when(!compact, |s| s.flex_1().min_h_0().overflow_y_scroll())
                            .when(compact, |s| s.flex_none())
                            .flex()
                            .flex_col()
                            .children(
                                (1..snapshot.history.len()).map(|i| play_row(snapshot, i, t, cx)),
                            ),
                    );
            }
            content = content.child(section);
        }
        // Keep Settings clear of the list even on a narrow window. At minimum
        // height the entire column scrolls so every action remains reachable.
        let bottom = if size.width < px(820.) { 66. } else { 16. };
        div()
            .absolute()
            .inset_0()
            .bg(rgb(t.base))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when(recents, |el| {
                        el.top(px(if compact { 50. } else { 60. }))
                            .bottom(px(bottom))
                    })
                    .when(compact, |el| el.on_scroll(|_, _, cx| cx.stop_propagation()))
                    .child(
                        div()
                            .id("start-content")
                            .size_full()
                            .when(compact, |el| el.overflow_y_scroll())
                            .child(content.when(!compact, |el| el.h_full())),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(14.))
                    .right(px(16.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(button(
                        cx,
                        "preferences",
                        "settings",
                        "Settings",
                        Command::Ui(Action::Settings),
                        t,
                        false,
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{presentation, sessions};

    #[test]
    fn start_screen_names_distinguish_sources_without_showing_magnet_parameters() {
        for (path, title, name, detail) in [
            (
                r"\\?\D:\Video\clip.mkv",
                "Metadata",
                "clip.mkv",
                r"\\?\D:\Video",
            ),
            (r"D:\Video\films.zip", "a/clip.mkv", "clip.mkv", "films.zip"),
            (
                r"D:\Video\films.rar",
                r"b\clip.mkv",
                "clip.mkv",
                "films.rar",
            ),
            (
                r"D:\Video\films.torrent",
                "c/clip.mkv",
                "clip.mkv",
                "films.torrent",
            ),
            (
                "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
                "d/clip.mkv",
                "clip.mkv",
                "Magnet link",
            ),
            (
                "https://example.org/file.mp4",
                "",
                "file.mp4",
                "example.org",
            ),
            (
                "https://example.org/Caf%C3%A9%20A+B.mp4",
                "Caf%C3%A9%20A+B.mp4",
                "Café A+B.mp4",
                "example.org",
            ),
            (
                "https://example.org/download",
                "movie.mp4",
                "movie.mp4",
                "example.org",
            ),
        ] {
            let item = sessions::Item {
                path: path.into(),
                title: title.into(),
                position: String::new(),
            };
            let (_, actual, origin) = presentation(&item);
            assert_eq!((actual.as_str(), origin), (name, detail));
        }
    }
}
