//! What Cubby's menus hold and what their rows do. The menus themselves
//! are Skaera's ([`skaera::widgets::PopoverMenu`]), drawn inside the window
//! rather than as native popups, and solid.
//! They open below their button, right edges aligned (above when there's no
//! room below), kept inside the window. A press anywhere else, or the wheel,
//! closes one and does nothing more; Escape closes it too; the arrows, Home, End, typing and Enter work
//! the rows.

use super::root::Cubby;
use skaera::prelude::*;
use skaera::widgets::{ItemKind, Menu, MenuItem, PopoverMenu};
use skaera::{Bounds, Context, Pixels, SharedString, WeakEntity, Window};

/// What a menu row does when chosen. The root view carries it out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MenuAction {
    /// Order the library.
    Sort(super::navigation::Sort),
    /// Use this Proton build for the open game (`None`: Cubby's default).
    Proton(Option<String>),
    /// Make this the Proton build new games use (`None`: Cubby's default).
    DefaultProton(Option<String>),
    /// Limit downloads to this much a second (`None`: no limit).
    SpeedLimit(Option<cubby_core::ByteCount>),
    /// Start the open game as it is, leaving its update ready for later.
    PlayWithoutUpdating,
    /// Check and repair the open game's files.
    Verify,
    /// Remove the open game from disk.
    Uninstall,
    /// Take an imported game out of the library (its files stay).
    Forget,
    /// Open the game's folder in the file manager.
    ShowFiles,
    /// Add the open game's launcher to the app grid, or make it again.
    AddToAppGrid,
    /// Take the open game's launcher out of the app grid.
    RemoveFromAppGrid,
    /// Show the user to friends as this.
    Status(cubby_proto::Status),
    /// Install the open game from this branch.
    Branch(String),
    /// Open the dialog for a beta code.
    BetaCode,
    /// Install the open game's files in this language.
    Language(String),
    /// Choose where to move the open game (the install dialog, moving).
    Move,
    /// How the open game updates (`None`: like the rest of its store's).
    GameUpdates(Option<bool>),
}

/// A Proton build menu's rows: Cubby's default (GE-Proton, which umu
/// fetches, decision 0025), then each build installed, newest first, the
/// chosen one checked. A chosen build that's no longer installed stays in
/// the list, saying so (the game then runs with GE-Proton).
pub(crate) fn proton_rows(
    installed: &[String],
    chosen: Option<&String>,
    action: fn(Option<String>) -> MenuAction,
) -> Vec<MenuRow> {
    let mut rows =
        vec![MenuRow::new("Default (GE-Proton)", action(None)).checked(chosen.is_none())];
    rows.extend(installed.iter().map(|build| {
        MenuRow::new(build.clone(), action(Some(build.clone()))).checked(chosen == Some(build))
    }));
    if let Some(chosen) = chosen
        && !installed.contains(chosen)
    {
        rows.push(
            MenuRow::new(
                format!("{chosen} (not installed)"),
                action(Some(chosen.clone())),
            )
            .checked(true),
        );
    }
    rows
}

/// One row of a menu.
#[derive(Debug, Clone)]
pub(crate) struct MenuRow {
    pub(crate) label: SharedString,
    /// Said beside the label, quieter: a branch's description.
    pub(crate) detail: Option<SharedString>,
    /// The current choice.
    pub(crate) checked: bool,
    pub(crate) action: MenuAction,
}

impl MenuRow {
    pub(crate) fn new(label: impl Into<SharedString>, action: MenuAction) -> MenuRow {
        MenuRow {
            label: label.into(),
            detail: None,
            checked: false,
            action,
        }
    }

    pub(crate) fn detail(mut self, detail: Option<impl Into<SharedString>>) -> MenuRow {
        self.detail = detail.map(Into::into);
        self
    }

    pub(crate) fn checked(mut self, checked: bool) -> MenuRow {
        self.checked = checked;
        self
    }
}

/// `rows` as a menu, each choosing through [`Cubby::menu_chosen`]. A menu
/// with a row checked is a choice of one: its rows are radio items. Item
/// `i`'s id is `row-{i}`.
pub(crate) fn menu_of(rows: &[MenuRow], cubby: WeakEntity<Cubby>) -> Menu {
    let choice = rows.iter().any(|row| row.checked);
    Menu::new().items(rows.iter().enumerate().map(|(index, row)| {
        let action = row.action.clone();
        let cubby = cubby.clone();
        let mut item = MenuItem::new(format!("row-{index}"), row.label.clone())
            .destructive(matches!(
                row.action,
                MenuAction::Uninstall | MenuAction::Forget
            ))
            .on_activate(move |window, cx| {
                let _ = cubby.update(cx, |cubby, cx| {
                    cubby.menu_chosen(action.clone(), window, cx)
                });
            });
        if choice {
            item = item.kind(ItemKind::Radio(row.checked));
        }
        if let Some(detail) = row.detail.clone() {
            item = item.detail(detail);
        }
        item
    }))
}

/// The open menu: the button it's from, and for a settings row's chooser
/// (not a [`skaera::widgets::MenuButton`]'s menu, which draws itself), its
/// rows and where it opens.
#[derive(Clone)]
pub(crate) struct OpenMenu {
    pub(crate) id: &'static str,
    rows: Vec<MenuRow>,
    at: Option<Bounds<Pixels>>,
}

impl OpenMenu {
    /// A [`skaera::widgets::MenuButton`]'s menu, which it draws itself.
    pub(crate) fn button(id: &'static str) -> OpenMenu {
        OpenMenu {
            id,
            rows: Vec::new(),
            at: None,
        }
    }
}

impl Cubby {
    /// Opens a menu of `rows` from a button drawn at `button`: a settings
    /// row's chooser, which says where it is as it's pressed
    /// (`skaera::widgets::ComboRow::on_open`).
    pub(super) fn open_menu_at(
        &mut self,
        button: Bounds<Pixels>,
        rows: Vec<MenuRow>,
        _window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        self.menu = Some(OpenMenu {
            id: "chooser",
            rows,
            at: Some(button),
        });
        cx.notify();
    }

    /// Opens or closes the menu of the [`skaera::widgets::MenuButton`]
    /// called `id`, which draws it.
    pub(super) fn toggle_menu_button(
        &mut self,
        id: &'static str,
        open: bool,
        cx: &mut Context<'_, Cubby>,
    ) {
        if open {
            self.menu = Some(OpenMenu::button(id));
        } else if self.menu.as_ref().is_some_and(|menu| menu.id == id) {
            self.menu = None;
        }
        cx.notify();
    }

    /// Whether the menu of the button called `id` is open.
    pub(super) fn menu_open_from(&self, id: &str) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.id == id)
    }

    /// Closes the open menu, if any, choosing nothing. The menu gives the
    /// focus back to what had it.
    pub(super) fn close_menu(&mut self, _window: &mut Window, cx: &mut Context<'_, Cubby>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }
}

/// The menu Cubby opened from a button of its own or a settings row, drawn
/// over everything in the window. Drawn while it fades out too (`leaving`).
pub(super) fn overlay(
    menu: &OpenMenu,
    leaving: bool,
    theme: &crate::theme::Theme,
    cx: &mut Context<'_, Cubby>,
) -> Option<impl IntoElement + use<>> {
    let at = menu.at?;
    let cubby = cx.entity().downgrade();
    let close = cubby.clone();
    let popover = PopoverMenu::new("menu", menu_of(&menu.rows, cubby))
        .anchor(at)
        .open(!leaving)
        .palette(theme)
        .min_width(220.)
        .on_close(move |window, cx| {
            let _ = close.update(cx, |cubby, cx| cubby.close_menu(window, cx));
        });
    Some(popover)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proton_rows_offer_the_default_and_every_build() {
        let installed = vec![
            "GE-Proton10-25".to_owned(),
            "Proton-CachyOS Latest".to_owned(),
        ];
        let labels = |rows: &[MenuRow]| -> Vec<(String, bool)> {
            rows.iter()
                .map(|row| (row.label.to_string(), row.checked))
                .collect()
        };
        let rows = proton_rows(&installed, None, MenuAction::Proton);
        assert_eq!(
            labels(&rows),
            [
                ("Default (GE-Proton)".to_owned(), true),
                ("GE-Proton10-25".to_owned(), false),
                ("Proton-CachyOS Latest".to_owned(), false),
            ]
        );
        let gone = "GE-Proton9-1".to_owned();
        let rows = proton_rows(&installed, Some(&gone), MenuAction::Proton);
        assert_eq!(
            labels(&rows).last().unwrap(),
            &("GE-Proton9-1 (not installed)".to_owned(), true)
        );
        assert!(!rows[0].checked);
    }

    #[test]
    fn a_menu_with_a_choice_is_of_radio_items_and_uninstall_is_red() {
        let rows = [
            MenuRow::new(
                "Name",
                MenuAction::Sort(crate::view::navigation::Sort::Title),
            )
            .checked(true),
            MenuRow::new("Size", MenuAction::Verify).detail(Some("12 GB")),
        ];
        let menu = menu_of(&rows, WeakEntity::new_invalid());
        let items = menu.top_items();
        assert_eq!(items[0].state(), ItemKind::Radio(true));
        assert_eq!(items[1].state(), ItemKind::Radio(false));
        assert_eq!(items[1].detail_text().map(|d| d.as_ref()), Some("12 GB"));
        assert_eq!(items[0].id().as_ref(), "row-0");
        let more = [
            MenuRow::new("Check files", MenuAction::Verify),
            MenuRow::new("Uninstall", MenuAction::Uninstall),
        ];
        let menu = menu_of(&more, WeakEntity::new_invalid());
        let items = menu.top_items();
        assert_eq!(items[0].state(), ItemKind::Plain);
        assert!(!items[0].is_destructive() && items[1].is_destructive());
    }
}

/// Each trigger participates in the same one-open-menu state.
pub(super) fn button(
    id: &'static str,
    cubby: &Cubby,
    cx: &mut Context<'_, Cubby>,
) -> skaera::widgets::MenuButton {
    skaera::widgets::MenuButton::new(id)
        .open(cubby.menu_open_from(id))
        .on_toggle(
            cx.listener(move |cubby, open: &bool, _, cx| cubby.toggle_menu_button(id, *open, cx)),
        )
}

/// Route all settings choosers through the same anchor and focus path.
pub(super) fn chooser(
    row: skaera::widgets::ComboRow,
    rows: Vec<MenuRow>,
    cx: &mut Context<'_, Cubby>,
) -> skaera::widgets::ComboRow {
    row.on_open(
        cx.listener(move |cubby, button: &Bounds<Pixels>, window, cx| {
            cubby.open_menu_at(*button, rows.clone(), window, cx)
        }),
    )
}
