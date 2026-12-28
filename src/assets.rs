use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets/icons/"]
#[prefix = "icons/"]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == "logo.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/logo.png"))));
        }
        Ok(Self::get(path).map(|f| f.data))
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Self::iter()
            .chain(std::iter::once(Cow::Borrowed("logo.png")))
            .filter(|p| p.starts_with(path))
            .map(|p| p.into_owned().into())
            .collect())
    }
}

#[cfg(test)]
mod icons {
    use super::*;

    #[test]
    fn all_controls_have_embedded_single_color_vectors() {
        for name in "play pause replay previous next back-10 forward-10 volume mute subtitles settings fullscreen exit-fullscreen more minimize maximize restore close appearance video chapters keyboard advanced check search chevron-down reset warning folder magnet download link off plus about playlist resync capture shaders goto properties history favorite trash arrow-up arrow-down speed-limited speed-unlimited edit".split_whitespace() {
            let path = format!("icons/{name}.svg");
            assert!(Assets.load(&path).unwrap().is_some(), "missing {path}");
        }
        for path in Assets::iter().filter(|name| name.ends_with(".svg")) {
            let bytes = Assets.load(&path).unwrap().unwrap();
            let xml = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
            assert_eq!(xml.root_element().attribute("viewBox"), Some("0 0 24 24"));
            for node in xml.descendants().filter(|node| node.is_element()) {
                assert!(matches!(node.tag_name().name(), "svg" | "path"));
                for attr in ["fill", "stroke"] {
                    assert!(matches!(
                        node.attribute(attr),
                        None | Some("white" | "none")
                    ));
                }
            }
        }
    }
}
