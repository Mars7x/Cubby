//! The game page's Overview tab: the game's description and facts from its
//! service.

use super::*;
use crate::theme::Theme;
use crate::view::parts::readable;
use cubby_core::Game;
use cubby_proto::ServiceInfo;
use skaera::prelude::*;
use skaera::widgets::{ActionRow, Button, ButtonSize, PreferencesGroup};
use skaera::{FontWeight, div, px};

/// The Overview tab: how far through its achievements (`achieved`,
/// unlocked of all, once known), the service's description (once there is
/// one), and details, with the game's folder. `service` is the game's,
/// `None` for an imported game.
#[allow(clippy::too_many_arguments)]
pub(super) fn overview(
    game: &Game,
    achieved: Option<(usize, usize)>,
    run_facts: Vec<(&'static str, String)>,
    service: Option<&ServiceInfo>,
    anti_cheat: Option<&cubby_proto::AntiCheat>,
    page_width: f32,
    theme: &Theme,
) -> impl IntoElement {
    let from_service = service.is_some();
    let name = service.map_or_else(|| "Added by you".to_owned(), |service| service.name.clone());
    let mut details = vec![
        ActionRow::new("Store")
            .value(name.clone())
            .build(theme)
            .into_any_element(),
    ];
    // How it runs: what runs it, ProtonDB's rating, its cloud saves.
    details.extend(run_facts.into_iter().map(|(label, value)| {
        ActionRow::new(label)
            .value(value)
            .build(theme)
            .into_any_element()
    }));
    if let Some(installation) = game.install.installation() {
        if !installation.version.is_empty() {
            details.push(
                ActionRow::new("Version")
                    .value(installation.version.clone())
                    .build(theme)
                    .into_any_element(),
            );
        }
        let folder = installation.path.clone();
        details.push(
            ActionRow::new("Folder")
                .subtitle(installation.path.display().to_string())
                .suffix(
                    Button::new("open-folder")
                        .size(ButtonSize::Small)
                        .label("Open folder")
                        .build(theme)
                        // The desktop's file manager, through Skaera.
                        .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                )
                .build(theme)
                .into_any_element(),
        );
    }
    if let Some(page) = game.store_page.clone() {
        details.push(
            ActionRow::new("Store page")
                .suffix(
                    Button::new("store-page")
                        .size(ButtonSize::Small)
                        .label("Open in browser")
                        .build(theme)
                        .debug_selector(|| "store-page".into())
                        .on_click(move |_, _, cx| cx.open_url(&page)),
                )
                .build(theme)
                .into_any_element(),
        );
    }
    tab_column(page_width)
        .debug_selector(|| "overview".into())
        // How far through its achievements, the bar in the game's accent
        // (option K).
        .children(achieved.map(|(unlocked, total)| {
            let percent = (unlocked * 100 + total / 2) / total.max(1);
            PreferencesGroup::new()
                .row(
                    div()
                        .debug_selector(|| "overview-achievements".into())
                        .py(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(format!("{unlocked} of {total} achievements")),
                                )
                                .child(
                                    div()
                                        .text_color(theme.muted)
                                        .font_weight(FontWeight::NORMAL)
                                        .child(format!("{percent}%")),
                                ),
                        )
                        .child(
                            skaera::widgets::ProgressBar::new(unlocked as f32 / total.max(1) as f32)
                                .id("overview-achievements-bar")
                                .label("Achievements unlocked")
                                .height(6.)
                                .fill(theme.accent)
                                .build(theme),
                        ),
                )
                .build(theme)
        }))
        // The store's description; until it's fetched, a line saying so. A
        // game the store describes no further has no About.
        .when(from_service && game.description.as_deref() != Some(""), |column| {
            let (text, colour) = match &game.description {
                Some(description) => (description.clone(), theme.text),
                None => (
                    format!("The store's description shows here once Cubby has fetched it from {name}."),
                    theme.muted,
                ),
            };
            column.child(
                PreferencesGroup::new().heading("About").row(
                    readable("about-text", text.clone())
                        .debug_selector(|| "about".into())
                        .py(px(18.))
                        .text_color(colour)
                        .font_weight(FontWeight::NORMAL)
                        .line_height(skaera::relative(1.5))
                        .child(text),
                ).build(theme),
            )
        })
        .children(anti_cheat.map(|found| anti_cheat_card(found, theme)))
        .child(
            PreferencesGroup::new()
                .heading("Details")
                .rows(details)
                .build(theme),
        )
}

/// The game's anti-cheat (option EN): which systems, whether one runs in the
/// kernel, how it stands on Linux and Proton, the risk of a ban playing
/// online through Cubby (Steam's games), and where that comes from.
fn anti_cheat_card(found: &cubby_proto::AntiCheat, theme: &Theme) -> skaera::AnyElement {
    use cubby_proto::{AntiCheatLinux, BanRisk};
    let good = theme.accent;
    let bad = theme.error;
    let value = |text: String, colour: skaera::Hsla| {
        div()
            .text_color(colour)
            .font_weight(FontWeight::MEDIUM)
            .child(text)
    };
    let mut uses = if found.systems.is_empty() {
        "Not named".to_owned()
    } else {
        found.systems.join(", ")
    };
    if found.kernel {
        uses.push_str(" (kernel level)");
    }
    let (linux, linux_colour) = match found.linux {
        AntiCheatLinux::Supported => ("Supported by the developer", good),
        AntiCheatLinux::Running => ("Runs, though not supported", good),
        AntiCheatLinux::Broken => ("Broken", bad),
        AntiCheatLinux::Denied => ("Not allowed by the developer", bad),
        AntiCheatLinux::Unknown => ("Not known", theme.muted),
    };
    let mut rows = vec![
        ActionRow::new("Uses")
            .suffix(value(uses, theme.text))
            .build(theme)
            .into_any_element(),
        ActionRow::new("Linux and Proton")
            .suffix(value(linux.to_owned(), linux_colour))
            .build(theme)
            .into_any_element(),
    ];
    // VAC acts only on its secured servers: playing offline never risks it.
    let vac_only = !found.systems.is_empty() && found.systems.iter().all(|system| system == "VAC");
    if let Some(risk) = found.ban_risk {
        let (text, colour) = match risk {
            // It runs beside Steam's own client (decision 0023).
            BanRisk::No => ("None, it runs with Steam", good),
            BanRisk::Possible if vac_only => {
                ("Possible on VAC-secured servers; offline is safe", bad)
            }
            BanRisk::Possible => ("Possible", bad),
            BanRisk::Yes => ("Yes", bad),
        };
        rows.push(
            ActionRow::new("Ban risk online")
                .id("ban-risk")
                .suffix(value(text.to_owned(), colour))
                .build(theme)
                .into_any_element(),
        );
    }
    rows.push(
        ActionRow::new("Sources")
            .value(found.sources.join(", "))
            .build(theme)
            .into_any_element(),
    );
    div()
        .debug_selector(|| "anti-cheat".into())
        .child(
            PreferencesGroup::new()
                .heading("Anti-cheat")
                .rows(rows)
                .build(theme),
        )
        .into_any_element()
}
