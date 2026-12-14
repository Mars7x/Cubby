//! Icons compiled into the binary, so the window needs no files installed
//! beside it. Those every app has, and the typeface, are the shared
//! widgets' (`skaera::widgets::icons`).

use skaera::{AssetSource, SharedString};
use std::borrow::Cow;

/// Serves icons by name (`"download"`), for `svg().path(..)`: Skiff's own,
/// then the shared widgets' (`"window-close"`).
pub(crate) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> skaera::Result<Option<Cow<'static, [u8]>>> {
        macro_rules! icons {
            ($($name:literal),* $(,)?) => {
                match path {
                    // Skiff's own icon, the one the desktop shows, for About.
                    "io.github.Mars7x.Skiff.svg" => Some(
                        include_bytes!("../../../data/icons/io.github.Mars7x.Skiff.svg").as_slice(),
                    ),
                    $($name => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice()),)*
                    _ => skaera::widgets::icons::Assets::icon(path),
                }
            };
        }
        let bytes = icons!(
            "back",
            "check",
            "chevron-down",
            "chevron-up",
            "circle-alert",
            "close",
            "cloud",
            "download",
            "drive",
            "epic",
            "external",
            "file",
            "folder",
            "gamepad",
            "gauge",
            "grip",
            "heart",
            "heart-filled",
            "history",
            "home",
            "library",
            "lock",
            "monitor",
            "more",
            "news",
            "package",
            "phone",
            "pause",
            "stop",
            "people",
            "forward",
            "play",
            "plus",
            "steam",
            "refresh-cw",
            "runners",
            "search",
            "settings",
            "sort",
            "store",
            "swap",
            "trophy",
            "window-close",
        );
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> skaera::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon file that isn't listed in `load` draws as nothing, silently.
    #[test]
    fn every_icon_file_is_served() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons");
        let mut checked = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "svg") {
                let name = path.file_stem().unwrap().to_str().unwrap();
                assert!(
                    Assets.load(name).unwrap().is_some(),
                    "{name}.svg isn't served"
                );
                checked += 1;
            }
        }
        assert!(checked > 0);
    }
}
