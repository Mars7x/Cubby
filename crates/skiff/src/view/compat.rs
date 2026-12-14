//! The Compatibility page: whether Windows games can run, which Proton
//! version they use, and the extras that run alongside games.
//!
//! The card at the top says whether Proton is set up (option AJ), and sets
//! it up on request; what runs Windows games is listed below the extras
//! (option AL).

use super::menu::MenuAction;
use super::parts::status_card;
use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{
    ActionRow, Banner, Button, ButtonSize, ComboRow, Footnote, LinkButton, PreferencesGroup,
    PreferencesPage,
};
use skaera::{AnyElement, Bounds, Context, Pixels, SharedString, div, px};
use skiff_proto::{Keeper, RunnerPart, Runners, SetupStep};

/// How a missing tool is installed.
enum Install {
    /// A Flatpak extension of Skiff's runtime: the command that installs it,
    /// copied for a terminal. Skiff can't install it from its sandbox.
    Extension(String),
    /// With the system's own packages, outside any Flatpak: where to read
    /// how.
    System(&'static str),
}

/// What each tool does, in one line, and how to install it.
fn about(tool: &str) -> (&'static str, Install) {
    // The extension's branch must be the runtime's; without one known,
    // Flatpak asks which.
    let extension = |name: &str| {
        let branch = skiff_core::sandbox::sandbox()
            .and_then(|sandbox| sandbox.runtime_branch.as_deref())
            .map(|branch| format!("//{branch}"))
            .unwrap_or_default();
        Install::Extension(format!(
            "flatpak install flathub org.freedesktop.Platform.VulkanLayer.{name}{branch}"
        ))
    };
    match tool {
        "Gamescope" => (
            "Runs a game in a window of its own, at the size you choose.",
            extension("gamescope"),
        ),
        "MangoHud" => (
            "Shows frame rate and timing over the game.",
            extension("MangoHud"),
        ),
        _ => (
            "Asks your computer for full speed while you play.",
            Install::System("https://github.com/FeralInteractive/gamemode#requirements"),
        ),
    }
}

/// Once an install command has been copied (option C): installed it?
/// Skiff sees a new extension only from a fresh sandbox, so it offers to
/// restart; pressed while a game runs, it says it waits for that.
fn restart_card(skiff: &Skiff, theme: &Theme, cx: &mut Context<'_, Skiff>) -> Option<AnyElement> {
    let tool = skiff.restart_for.clone()?;
    let store = skiff.store.read(cx);
    let playing = store.running_games().next().map(|(game, _)| {
        store
            .game(game)
            .map_or("the game", |game| game.title.as_str())
            .to_owned()
    });
    // A banner (option C): what to do about it, a button while there's
    // something to press.
    let (title, ask) = match (skiff.restart_asked, playing) {
        (false, _) => (
            format!(
                "Installed {tool}? Skiff sees it after a restart. Downloads carry on where they were."
            ),
            true,
        ),
        (true, Some(game)) => (
            format!(
                "Restarts when you stop playing: Skiff restarts once {game} closes and its saves are sent up."
            ),
            false,
        ),
        (true, None) => (
            "Restarting: Skiff opens again in a moment.".to_owned(),
            false,
        ),
    };
    let mut banner = Banner::new("restart-card", title)
        .icon("refresh-cw")
        .inset(0.)
        .palette(theme)
        .focus_ring(&skiff.ring);
    if ask {
        banner = banner.button(
            "Restart Skiff",
            cx.listener(|skiff, _, _, cx| {
                skiff.restart_asked = true;
                skiff.store.update(cx, |store, cx| store.restart(cx));
                cx.notify();
            }),
        );
    }
    Some(banner.into_any_element())
}

/// The card at the top: set up, setting up, or ready.
fn proton_card(
    runners: Option<&Runners>,
    default: Option<&String>,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    if let Some(step) = runners.and_then(|runners| runners.setting_up) {
        let (number, doing) = match step {
            SetupStep::Proton => (1, "Downloading GE-Proton"),
            SetupStep::Runtime => (2, "Downloading the Steam Linux Runtime"),
            SetupStep::Checking => (3, "Trying it out"),
        };
        return status_card(
            "download",
            "Setting up Proton",
            doing,
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(skaera::widgets::text::BODY.px())
                    .text_color(theme.muted)
                    .child(skaera::widgets::Spinner::new(
                        "proton-setup",
                        16.,
                        theme.muted,
                    ))
                    .child(format!("Step {number} of 3"))
                    .into_any_element(),
            ),
            theme,
        )
        .into_any_element();
    }
    if let Some(runners) = runners.filter(|runners| runners.ready) {
        let proton = match default {
            Some(name) => name.clone(),
            None => runners
                .proton
                .iter()
                .find(|part| part.name == "GE-Proton")
                .map_or_else(|| "GE-Proton".to_owned(), named),
        };
        let umu = runners
            .umu
            .as_ref()
            .map_or_else(|| "umu-launcher".to_owned(), named);
        return status_card(
            "check",
            "Ready for Windows games",
            format!(
                "{proton}, {umu} and the Steam Linux Runtime are set up. Each updates when a game starts."
            ),
            None,
            theme,
        )
        .into_any_element();
    }
    let action = runners.is_some().then(|| {
        Button::new("set-up-proton")
            .size(ButtonSize::Small)
            .label("Set up now")
            .build(theme)
            .debug_selector(|| "set-up-proton".into())
            .on_click(cx.listener(|skiff, _, _, cx| {
                skiff.store.update(cx, |store, cx| store.set_up_runners(cx))
            }))
            .into_any_element()
    });
    status_card(
        "download",
        "Windows games need Proton",
        "Skiff sets it up the first time you play a Windows game, or now, so that first start is quick. About 1 GB.",
        action,
        theme,
    )
    .into_any_element()
}

/// A part with its version: "umu-launcher 1.4.4".
fn named(part: &RunnerPart) -> String {
    match &part.version {
        Some(version) => format!("{} {version}", part.name),
        None => part.name.clone(),
    }
}

/// Who keeps a part, as its row says it.
fn kept(keeper: Keeper) -> &'static str {
    match keeper {
        Keeper::Skiff => "comes with Skiff",
        Keeper::Umu => "kept up to date by umu-launcher",
        Keeper::Steam => "found in Steam's folders",
    }
}

/// What runs Windows games, a row each (option AL).
fn installed_rows(runners: &Runners, theme: &Theme) -> Vec<AnyElement> {
    let row = |name: String, detail: String, version: String| {
        ActionRow::new(name)
            .subtitle(detail)
            .value(version)
            .build(theme)
            .into_any_element()
    };
    let part = |name: &str, purpose: &str, found: Option<&RunnerPart>| match found {
        Some(part) => row(
            name.to_owned(),
            format!("{purpose}, {}", kept(part.keeper)),
            part.version.clone().unwrap_or_default(),
        ),
        None => row(
            name.to_owned(),
            purpose.to_owned(),
            "Not set up yet".to_owned(),
        ),
    };
    let mut rows = vec![
        part(
            "umu-launcher",
            "Starts Windows games with Proton",
            runners.umu.as_ref(),
        ),
        part(
            "Steam Linux Runtime",
            "The libraries games run against",
            runners.runtime.as_ref(),
        ),
    ];
    for build in &runners.proton {
        let kept = kept(build.keeper);
        let detail = kept[..1].to_uppercase() + &kept[1..];
        rows.push(row(
            build.name.clone(),
            detail,
            build.version.clone().unwrap_or_default(),
        ));
    }
    if runners.proton.is_empty() {
        rows.push(part("Proton", "What Windows games run in", None));
    }
    rows
}

pub(super) fn body(
    skiff: &Skiff,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let store = skiff.store.read(cx);
    let proton = store
        .preferences()
        .and_then(|preferences| preferences.new_games.proton.clone());
    let tools = store.tools().to_vec();
    let runners = store.runners().cloned();

    let rows = super::menu::proton_rows(
        store.proton_builds(),
        proton.as_ref(),
        MenuAction::DefaultProton,
    );
    let version = ComboRow::new(
        "default-proton",
        "Version",
        proton.clone().unwrap_or_else(|| "Default".to_owned()),
    )
    .subtitle("What Windows games use, unless a game picks its own")
    .on_open(
        cx.listener(move |skiff, button: &Bounds<Pixels>, window, cx| {
            skiff.open_menu_at(*button, rows.clone(), window, cx);
        }),
    )
    .build(theme);

    // Each extra a row: what it does, and installed or the way to install
    // it.
    let tiles = tools.into_iter().map(|tool| {
        let (purpose, install) = about(&tool.name);
        let row = ActionRow::new(tool.name.clone()).id(format!("tool-{}", tool.name));
        if tool.installed {
            return row.subtitle(purpose).value("Installed").build(theme);
        }
        let id = format!("install-{}", tool.name);
        let way = match install {
            Install::Extension(command) => {
                let name = tool.name.clone();
                Button::new(SharedString::from(id.clone()))
                    .size(ButtonSize::Small)
                    .label("Copy command")
                    .tooltip("Copy the command that installs it")
                    .build(theme)
                    .debug_selector(move || id.clone())
                    .on_click(cx.listener(move |skiff, _, _, cx| {
                        cx.write_to_clipboard(skaera::ClipboardItem::new_string(command.clone()));
                        skiff.show_notice(
                            format!("Copied. Paste it into a terminal to install {name}.").into(),
                            cx,
                        );
                        skiff.restart_for = Some(name.clone());
                    }))
                    .into_any_element()
            }
            Install::System(page) => LinkButton::new(id, page, "How to install")
                .build(theme, cx)
                .into_any_element(),
        };
        row.subtitle(format!("{purpose} Not installed."))
            .suffix(way)
            .build(theme)
    });
    let tiles: Vec<_> = tiles.collect();

    let mut page =
        PreferencesPage::new("compatibility", page_width).track_scroll(&skiff.settings_scroll);
    if let Some(card) = restart_card(skiff, theme, cx) {
        page = page.child(card);
    }
    page = page
        .child(proton_card(runners.as_ref(), proton.as_ref(), theme, cx))
        .group(PreferencesGroup::new().heading("Proton").row(version))
        .group(
            PreferencesGroup::new()
                .heading("Extras while playing")
                .rows(tiles),
        );
    if let Some(runners) = runners.as_ref() {
        page = page.group(
            PreferencesGroup::new()
                .heading("What runs Windows games")
                .rows(installed_rows(runners, theme)),
        );
    }
    page.footnote(Footnote::new(
        "Skiff keeps umu-launcher and the Steam Linux Runtime up to date along with Proton.",
    ))
    .build(theme)
    .into_any_element()
}
