//! The Keyboard shortcuts dialog (Skaera's `ShortcutsDialog`): Skiff's keys
//! as they're bound (`root::bind_keys` and `Skiff::key_down`), and the
//! library's (Skaera's grid view). Opened with Ctrl+? as GNOME's apps do,
//! and from Settings beside About.

use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{ShortcutsDialog, ShortcutsItem, ShortcutsSection};
use skaera::{AnyElement, Context};

/// Skiff's keyboard shortcuts, grouped as the window is: what works
/// anywhere, moving about, and the library.
pub(crate) fn sections() -> Vec<ShortcutsSection> {
    vec![
        ShortcutsSection::new("General")
            .item(ShortcutsItem::new("Search", "ctrl-f").or("start typing"))
            .item(ShortcutsItem::new("Keyboard shortcuts", "Ctrl+?"))
            .item(ShortcutsItem::new("Settings", "Ctrl+,"))
            .item(ShortcutsItem::new("Close the window", "ctrl-w").or("ctrl-q")),
        ShortcutsSection::new("Moving about")
            .item(ShortcutsItem::new("Back", "alt-left"))
            .item(ShortcutsItem::new("Leave a game or a profile", "escape").or("backspace"))
            .item(ShortcutsItem::new("Forward", "alt-right"))
            .item(ShortcutsItem::new("Next section", "tab"))
            .item(ShortcutsItem::new("Previous section", "shift-tab"))
            .item(ShortcutsItem::new(
                "From a shop's page to the header",
                "ctrl-l",
            ))
            .item(ShortcutsItem::new(
                "Close search, a menu or a dialog",
                "escape",
            )),
        ShortcutsSection::new("Library")
            .item(
                ShortcutsItem::new("Move between games", "left")
                    .or("right")
                    .or("up")
                    .or("down"),
            )
            .item(ShortcutsItem::new("First or last game", "home").or("end"))
            .item(ShortcutsItem::new("A screen up or down", "pageup").or("pagedown"))
            .item(ShortcutsItem::new("Open the game", "enter")),
    ]
}

impl Skiff {
    pub(super) fn open_shortcuts(&mut self, cx: &mut Context<'_, Skiff>) {
        self.shortcuts = Some(());
        cx.notify();
    }

    pub(super) fn close_shortcuts(&mut self, cx: &mut Context<'_, Skiff>) {
        if self.shortcuts.take().is_some() {
            cx.notify();
        }
    }
}

pub(super) fn dialog(
    phase: super::motion::Phase,
    over_art: bool,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let skiff = cx.entity().downgrade();
    ShortcutsDialog::new("shortcuts")
        .sections(sections())
        // Over a game's page, which blurs its art, glass (Skaera's surface
        // rule).
        .palette(&super::dialog_palette(theme, over_art))
        .phase(phase)
        .on_close(move |_, cx| {
            let _ = skiff.update(cx, |skiff, cx| skiff.close_shortcuts(cx));
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::sections;

    #[test]
    fn every_shortcut_says_what_it_does_and_its_keys() {
        let sections = sections();
        assert_eq!(
            sections
                .iter()
                .map(|s| s.title.as_ref())
                .collect::<Vec<_>>(),
            ["General", "Moving about", "Library"]
        );
        for section in &sections {
            for item in &section.items {
                assert!(!item.title.is_empty());
                assert!(!item.accelerators.is_empty(), "{}", item.title);
            }
        }
        let search = &sections[0].items[0];
        assert_eq!(search.spoken_keys(), "Ctrl+F or start typing");
        assert_eq!(sections[0].items[1].spoken_keys(), "Ctrl+?");
    }
}
