//! Show source resolution and graph startup on the actual player surface.
use super::*;
use crate::recent::leaf;
use url::Url;

// The loopback URL belongs to the graph. Display the original source, without
// tracker URLs, HTTP credentials, signed query parameters or fragments.
fn source_label(source: &str) -> String {
    if source
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
    {
        if let Ok(url) = Url::parse(source) {
            if let Some(name) = url.query_pairs().find_map(|(key, value)| {
                (key == "dn" && !value.trim().is_empty() && !value.contains("://"))
                    .then(|| value.into_owned())
            }) {
                return name;
            }
            if let Some(link) = crate::recent::original(source) {
                return link.split('&').next().unwrap_or_default().to_owned();
            }
        }
        return "Magnet link".into();
    }
    if source.contains("://") {
        let Ok(mut url) = Url::parse(source) else {
            return "Network stream".into();
        };
        url.set_query(None);
        url.set_fragment(None);
        if url.set_password(None).is_err() || url.set_username("").is_err() {
            return "Network stream".into();
        }
        return url.to_string();
    }
    leaf(source).to_owned()
}

fn description(source: &str, member: Option<&str>) -> (&'static str, String) {
    let label = source_label(source);
    let (status, detail) = if media::is_archive(source) {
        match member {
            Some(name) => (
                "Loading file",
                format!("{label}\\{}", name.replace('/', "\\")),
            ),
            None => ("Reading archive", label),
        }
    } else if media::is_torrent(source) {
        match member {
            Some(name) => ("Buffering video", name.to_owned()),
            None if source
                .get(..7)
                .is_some_and(|s| s.eq_ignore_ascii_case("magnet:")) =>
            {
                ("Reading torrent metadata for magnet", label)
            }
            None => ("Reading torrent metadata", label),
        }
    } else if media::http(source) {
        ("Streaming HTTP link", label)
    } else {
        ("Loading file", label)
    };
    (status, detail.chars().filter(|c| !c.is_control()).collect())
}

pub(super) fn view(
    player: &Player,
    model: &Model,
    theme: &Theme,
    reduce_motion: bool,
    w: &Window,
    cx: &Context<Player>,
) -> Div {
    let member = match player.session.opening {
        Opening::Waiting(id) => player
            .entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.name.as_str()),
        Opening::Native(_) if player.selected.is_some() => Some(player.title.as_str()),
        _ => None,
    };
    let (status, detail) = description(&player.source, member);
    let size = w.viewport_size();
    let footer = model.footer_height(size.width.into(), size.height.into());
    let top = if model.fullscreen { 0. } else { 48. };
    let available = f32::from(size.height) - top - footer;
    let compact = available < 180.;
    let spinner = svg()
        .path("icons/loading.svg")
        .size(px(if compact { 24. } else { 40. }))
        .flex_none()
        .text_color(rgb(theme.video_accent))
        .when(!reduce_motion, |s| {
            s.with_timed_transformation(TimedTransformation::rotation(
                Duration::from_millis(900),
                Transformation::default(),
            ))
        });
    let text = div()
        .id("playback-status")
        .role(Role::Status)
        .aria_label(format!("{status} {detail}"))
        .min_w_0()
        .max_w_full()
        .flex()
        .flex_col()
        .gap(px(4.))
        .when(!compact, |el| el.items_center().text_center())
        .child(
            div()
                .max_w_full()
                .truncate()
                .typeset(Type::WindowTitle)
                .text_color(white())
                .child(status),
        )
        .when(!detail.is_empty() && available >= 44., |el| {
            el.child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_ellipsis_middle()
                    .typeset(Type::Label)
                    .text_color(white().opacity(0.7))
                    .child(detail),
            )
        });
    let cancel = button(
        cx,
        "cancel",
        "close",
        "Cancel",
        Command::Cancel,
        theme,
        false,
    )
    .h(px(32.))
    .px(px(12.))
    .bg(white().opacity(0.09))
    .text_color(white())
    .hover(|s| s.bg(white().opacity(0.16)))
    .focus_visible(|s| s.border_1().border_color(white()));
    div()
        .absolute()
        .inset_0()
        .bg(black())
        .pt(px(top))
        .pb(px(footer))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w((size.width - px(32.)).min(px(720.)).max(px(0.)))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(if compact { 10. } else { 18. }))
                .when(!compact, |el| el.flex_col())
                .child(spinner)
                .child(text)
                .child(cancel),
        )
}

#[cfg(test)]
mod tests {
    use super::{Instant, Opening, description, source_label};

    #[test]
    fn source_captions_describe_the_current_phase_and_hide_private_urls() {
        let magnet = "MAGNET:?xt=urn:btih:0123456789012345678901234567890123456789&dn=Episode%202&tr=https://private/key";
        assert_eq!(
            description(magnet, None),
            ("Reading torrent metadata for magnet", "Episode 2".into())
        );
        assert_eq!(
            description(magnet, Some("movie.mkv")),
            ("Buffering video", "movie.mkv".into())
        );
        let bare = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789";
        assert_eq!(
            source_label(&format!(
                "{bare}&tr=udp://example.org/announce&token=secret"
            )),
            bare
        );
        assert_eq!(
            description(
                "https://user:pw@example.org/a.mp4?token=secret#private",
                None
            ),
            ("Streaming HTTP link", "https://example.org/a.mp4".into())
        );
        assert_eq!(
            description("https://example.org/a.torrent?key=secret", None),
            (
                "Reading torrent metadata",
                "https://example.org/a.torrent".into()
            )
        );
        assert_eq!(
            description(r"C:\Videos\Season.rar", Some("Disc/Episode.mkv")),
            ("Loading file", r"Season.rar\Disc\Episode.mkv".into())
        );
        assert_eq!(
            description(r"C:\Videos\test.zip", None),
            ("Reading archive", "test.zip".into())
        );
        assert_eq!(
            description(r"C:\Videos\Movie.mkv", None),
            ("Loading file", "Movie.mkv".into())
        );
    }

    #[test]
    fn pending_selection_hides_the_old_graph_but_not_the_chooser() {
        for phase in [
            Opening::Resolving,
            Opening::Waiting(2),
            Opening::Native(Instant::now()),
        ] {
            assert!(phase.loading(2));
            assert!(phase.loading(0));
        }
        assert!(Opening::Idle.loading(1));
        assert!(!Opening::Idle.loading(2));
        assert!(!Opening::Idle.loading(0));
        assert!(!Opening::Choosing.loading(0));
    }
}
