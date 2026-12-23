//! Icons compiled into the binary, so the window needs no files installed
//! beside it: the services' logos are Cubby's, and the rest, with the
//! typeface, the shared widgets' (`skaera::widgets::icons`).

use skaera::{AssetSource, SharedString};
use std::borrow::Cow;

/// Serves icons by name (`"download"`), for `svg().path(..)`: Cubby's own,
/// then the shared widgets' (`"window-close"`).
pub(crate) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> skaera::Result<Option<Cow<'static, [u8]>>> {
        macro_rules! icons {
            ($($name:literal),* $(,)?) => {
                match path {
                    // Cubby's own icon, the one the desktop shows, for About.
                    "io.github.Mars7x.Cubby.svg" => Some(
                        include_bytes!("../../../data/icons/hicolor/scalable/apps/io.github.Mars7x.Cubby.svg").as_slice(),
                    ),
                    $($name => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice()),)*
                    _ => skaera::widgets::icons::Assets::icon(shared(path)),
                }
            };
        }
        let bytes = icons!(
            "epic",
            "epic-outline",
            "epic-store",
            "steam",
            "steam-outline",
            "steam-store",
        );
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> skaera::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// What the shared set calls an icon Cubby has its own name for.
fn shared(name: &str) -> &str {
    match name {
        "back" => "go-previous",
        "check" => "object-select",
        "chevron-down" => "pan-down",
        "chevron-up" => "pan-up",
        "circle-alert" => "dialog-warning",
        "close" => "edit-clear",
        "external" => "external-link",
        "forward" => "go-next",
        "gamepad" => "input-gaming",
        "home" => "house",
        "more" => "view-more",
        "people" => "system-users",
        "plus" => "list-add",
        "refresh-cw" => "view-refresh",
        "runners" => "notes",
        "search" => "system-search",
        name => name,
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
        for name in ["back", "gamepad", "people", "runners", "library", "store"] {
            assert!(Assets.load(name).unwrap().is_some(), "{name} isn't served");
        }
    }
}
