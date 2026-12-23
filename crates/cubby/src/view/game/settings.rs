//! The game page's Settings tab: how the game runs, and its launch options.

use super::*;
use crate::theme::Theme;
use crate::view::menu::{MenuAction, MenuRow};
use crate::view::root::Cubby;
use cubby_core::{Game, GameSettings, Gamescope, Runner};
use skaera::prelude::*;
use skaera::widgets::{ActionRow, ComboRow, EntryRow, PreferencesGroup, SwitchRow};
use skaera::{AnyElement, Bounds, Context, FontWeight, Pixels, div};

/// The Settings tab, in the same sections as the Settings page: how the game
/// runs, its launch options, and what runs alongside it. Plain words first,
/// with the tool behind each in the small print.
pub(super) fn settings_tab(
    cubby: &Cubby,
    game: &Game,
    settings: Option<GameSettings>,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> impl IntoElement {
    let Some(settings) = settings else {
        return div()
            .text_color(theme.muted)
            .font_weight(FontWeight::NORMAL)
            .child("Loading settings…")
            .into_any_element();
    };

    let compatibility: Vec<AnyElement> = match &settings.runner {
        Runner::Proton { build } => {
            let rows = crate::view::menu::proton_rows(
                cubby.store.read(cx).proton_builds(),
                build.as_ref(),
                MenuAction::Proton,
            );
            vec![chooser(
                "proton-build",
                "Proton version",
                "Which Proton runs this game",
                build.clone().unwrap_or_else(|| "Default".to_owned()),
                rows,
                theme,
                cx,
            )]
        }
        Runner::Native => vec![
            ActionRow::new("Runs on Linux")
                .subtitle("Without Proton")
                .build(theme)
                .into_any_element(),
        ],
    };

    let mut toggles: Vec<(&'static str, &'static str, &'static str, bool, Toggle)> = vec![(
        "gamescope",
        "Run in a window of its own",
        "Gamescope",
        settings.gamescope.is_some(),
        |s| {
            s.gamescope = match s.gamescope {
                Some(_) => None,
                None => Some(Gamescope::default()),
            }
        },
    )];
    // MangoHud isn't made for every computer (ARM).
    let overlay = cubby.store.read(cx).offers_tool("MangoHud");
    if overlay {
        toggles.push((
            "mangohud",
            "Frame rate overlay",
            "MangoHud",
            settings.mangohud,
            |s| s.mangohud = !s.mangohud,
        ));
    }
    // How MangoHud starts, while it's on.
    if overlay && settings.mangohud {
        toggles.push((
            "mangohud-hidden",
            "Start the overlay hidden",
            "Right Shift+Backspace shows it",
            settings.mangohud_hidden,
            |s| s.mangohud_hidden = !s.mangohud_hidden,
        ));
    }
    toggles.push((
        "gamemode",
        "Full speed while playing",
        "GameMode",
        settings.gamemode,
        |s| s.gamemode = !s.gamemode,
    ));
    if cubby.store.read(cx).features(game.id.source()).cloud_saves
        && !super::saves::always_synced(&game.id)
    {
        toggles.push((
            "sync-saves",
            "Sync saves to the cloud",
            "Before and after each session",
            settings.sync_saves,
            |s| s.sync_saves = !s.sync_saves,
        ));
    }
    let store = cubby.store.clone();
    let id = game.id.clone();
    let playing: Vec<AnyElement> = toggles
        .into_iter()
        .map(|(key, label, detail, on, toggle)| {
            let (store, id, mut changed) = (store.clone(), id.clone(), settings.clone());
            toggle(&mut changed);
            // Keyed by game too, so opening another game's page doesn't slide.
            SwitchRow::new(format!("{id}/{key}"), label, on)
                .subtitle(detail)
                .on_toggle(move |_, _, cx| {
                    let changed = changed.clone();
                    store.update(cx, |store, cx| store.set_settings(id.clone(), changed, cx));
                })
                .build(theme)
                .debug_selector(move || format!("setting-{key}"))
                .into_any_element()
        })
        .collect();

    let compatibility: Vec<AnyElement> = version_row(cubby, game, theme, cx)
        .into_iter()
        .chain(language_row(cubby, game, theme, cx))
        .chain(compatibility)
        .collect();
    tab_column(page_width)
        .debug_selector(|| "game-settings".into())
        .child(
            PreferencesGroup::new()
                .heading("Compatibility")
                .rows(compatibility)
                .build(theme),
        )
        .child(
            PreferencesGroup::new()
                .heading("Launch options")
                .row(launch_options(cubby, game, &settings, theme, cx))
                .build(theme),
        )
        .child(
            PreferencesGroup::new()
                .heading("While playing")
                .rows(playing)
                .build(theme),
        )
        .when_some(
            updates_row(cubby, game, &settings, theme, cx),
            |tab, row| {
                tab.child(
                    PreferencesGroup::new()
                        .heading("Updates")
                        .row(row)
                        .build(theme),
                )
            },
        )
        .into_any_element()
}

/// When the game updates: like the rest of its store's games (the switch on
/// the Settings page), automatically, or only when asked. Imported games
/// have no updates to choose about.
fn updates_row(
    cubby: &Cubby,
    game: &Game,
    settings: &GameSettings,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Option<AnyElement> {
    let source = game.id.source();
    if source == cubby_core::Source::Imported {
        return None;
    }
    let store = cubby.store.read(cx);
    let name = store.service_name(source);
    let store_updates = store
        .preferences()
        .is_some_and(|preferences| preferences.updates_automatically(source));
    let choice = settings.updates;
    let like_store = format!("Same as {name}");
    let rows = vec![
        MenuRow::new(like_store.clone(), MenuAction::GameUpdates(None)).checked(choice.is_none()),
        MenuRow::new("Automatically", MenuAction::GameUpdates(Some(true)))
            .checked(choice == Some(true)),
        MenuRow::new("Only when I ask", MenuAction::GameUpdates(Some(false)))
            .checked(choice == Some(false)),
    ];
    let label = match choice {
        None => like_store,
        Some(true) => "Automatically".to_owned(),
        Some(false) => "Only when I ask".to_owned(),
    };
    // Says what "like the others" means today, so the choice isn't a riddle.
    let detail = if store_updates {
        format!("{name} updates its games automatically")
    } else {
        format!("{name} updates its games when you ask")
    };
    Some(chooser(
        "game-updates",
        "Update this game",
        detail,
        label,
        rows,
        theme,
        cx,
    ))
}

/// A row choosing from a menu of `rows`, which opens at its chooser.
fn chooser(
    id: &'static str,
    title: &'static str,
    detail: impl Into<skaera::SharedString>,
    value: impl Into<skaera::SharedString>,
    rows: Vec<MenuRow>,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    ComboRow::new(id, title, value)
        .subtitle(detail)
        .on_open(
            cx.listener(move |cubby, button: &Bounds<Pixels>, window, cx| {
                cubby.open_menu_at(*button, rows.clone(), window, cx);
            }),
        )
        .build(theme)
        .into_any_element()
}

/// The launch options: what they do in a line, then a field across the
/// section holding them. What's typed is what they are: it's saved as it's
/// typed (`Cubby::save_arguments`), with no step to open or confirm.
pub(super) fn launch_options(
    cubby: &Cubby,
    game: &Game,
    settings: &GameSettings,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    // The field takes this game's options when its page first shows them.
    if cubby.arguments_for.borrow().as_ref() != Some(&game.id) {
        *cubby.arguments_for.borrow_mut() = Some(game.id.clone());
        let text = crate::view::format::join_arguments(&settings.arguments);
        cubby
            .arguments
            .update(cx, |input, cx| input.set_text(text, cx));
    }
    EntryRow::new("arguments", cubby.arguments.clone())
        .subtitle("Added to the game's command line when it starts.")
        .build(theme, cx)
        .into_any_element()
}

/// Changes a copy of the settings the way one switch does.
type Toggle = fn(&mut GameSettings);

/// What a branch is called in the window: the public one "Public", a beta
/// by its name at the store.
fn branch_label(name: &str) -> String {
    if name == "public" {
        "Public".to_owned()
    } else {
        name.to_owned()
    }
}

/// The game's branch (option DH): a menu of its public version and its
/// betas, with "Enter a beta code…" while some branch is behind one. Shown
/// where there's a choice to make.
fn version_row(
    cubby: &Cubby,
    game: &Game,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Option<AnyElement> {
    let branches = cubby.store.read(cx).branches(&game.id)?.clone();
    if branches.list.len() < 2 && !branches.locked {
        return None;
    }
    let mut rows: Vec<crate::view::menu::MenuRow> = branches
        .list
        .iter()
        .map(|branch| {
            crate::view::menu::MenuRow::new(
                branch_label(&branch.name),
                MenuAction::Branch(branch.name.clone()),
            )
            .detail(branch.description.clone())
            .checked(branch.name == branches.chosen)
        })
        .collect();
    if branches.locked {
        rows.push(crate::view::menu::MenuRow::new(
            "Enter a beta code…",
            MenuAction::BetaCode,
        ));
    }
    Some(chooser(
        "branch",
        "Version",
        "Which of the game's branches to install",
        branch_label(&branches.chosen),
        rows,
        theme,
        cx,
    ))
}

/// What Steam's name for a language is in the window: "German" for
/// "german", "Simplified Chinese" for "schinese".
pub(crate) fn language_name(name: &str) -> String {
    match name {
        "schinese" => "Simplified Chinese".to_owned(),
        "tchinese" => "Traditional Chinese".to_owned(),
        "koreana" => "Korean".to_owned(),
        "brazilian" => "Portuguese (Brazil)".to_owned(),
        "latam" => "Spanish (Latin America)".to_owned(),
        "spanish" => "Spanish (Spain)".to_owned(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        }
    }
}

/// The game's language: a menu of those its files come in, shown where
/// there's more than one.
fn language_row(
    cubby: &Cubby,
    game: &Game,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Option<AnyElement> {
    let branches = cubby.store.read(cx).branches(&game.id)?.clone();
    if branches.languages.len() < 2 {
        return None;
    }
    let rows: Vec<crate::view::menu::MenuRow> = branches
        .languages
        .iter()
        .map(|language| {
            crate::view::menu::MenuRow::new(
                language_name(language),
                MenuAction::Language(language.clone()),
            )
            .checked(*language == branches.language)
        })
        .collect();
    Some(chooser(
        "language",
        "Language",
        "The language of its voices and text",
        language_name(&branches.language),
        rows,
        theme,
        cx,
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn steams_language_names_read_as_words() {
        assert_eq!(super::language_name("german"), "German");
        assert_eq!(super::language_name("schinese"), "Simplified Chinese");
        assert_eq!(super::language_name("brazilian"), "Portuguese (Brazil)");
    }
}
