//! The game page's Add-ons tab: optional parts and DLC (decision 0013).

use super::*;
use crate::theme::Theme;
use crate::view::parts::status_card;
use crate::view::root::Cubby;
use cubby_core::Game;
use cubby_proto::Request;
use skaera::prelude::*;
use skaera::widgets::preferences::row_value;
use skaera::widgets::{ActionRow, Button, ButtonSize, PreferencesGroup};
use skaera::widgets::{Tag, TagTone};
use skaera::{AnyElement, Context, div, px};

/// The Add-ons tab (option X, from mockups): the game's DLC the account
/// owns, and the parts of its build a player may leave out (selective
/// downloads), each installed or removed on its own once the game is
/// installed (`Request::ChangeAddOns`); until then, chosen in the install
/// dialog.
pub(super) fn add_ons(
    cubby: &Cubby,
    game: &Game,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let column = tab_column(page_width).debug_selector(|| "add-ons".into());
    let store = cubby.store.read(cx);
    let service = store.service_name(game.id.source());
    let prep = store.install_prep(&game.id).cloned().unwrap_or_default();
    let job = store.job_for(&game.id).map(|job| job.kind.clone());
    let busy = job.is_some();
    // The add-ons a change under way ends with, to tell its rows from the
    // rest.
    let changing: Option<Vec<String>> = match job {
        Some(cubby_core::JobKind::ChangeAddOns { options, .. }) => Some(options),
        _ => None,
    };
    let Some(options) = prep.options.filter(|options| options.size.is_some()) else {
        let failed = prep.sizes_failed.clone();
        return column
            .child(match failed {
                Some(why) => status_card(
                    "circle-alert",
                    "Couldn’t check the game’s add-ons",
                    why,
                    None,
                    theme,
                )
                .into_any_element(),
                None => status_card(
                    "download",
                    "Checking the game’s add-ons",
                    format!("Asking {service} what DLC you own and which parts of the game are optional."),
                    Some(
                        skaera::widgets::Spinner::new("add-ons-checking", 18., theme.muted)
                            .into_any_element(),
                    ),
                    theme,
                )
                .into_any_element(),
            })
            .into_any_element();
    };
    if options.parts.is_empty() {
        return column
            .child(status_card(
                "download",
                "No add-ons for this game",
                "It has no DLC you own, and no parts you can leave out: it installs whole.",
                None,
                theme,
            ))
            .into_any_element();
    }
    let installation = game.install.installation().cloned();
    let chosen: Vec<String> = installation
        .as_ref()
        .map(|installation| installation.options.clone())
        .unwrap_or_default();
    let row = |index: usize, part: &cubby_proto::OptionalPart| {
        let has = chosen.contains(&part.id);
        let detail = if part.description.is_empty() {
            part.size.to_string()
        } else {
            part.description.clone()
        };
        let action: AnyElement = if !part.installable {
            row_value("Included", theme).into_any_element()
        } else if installation.is_none() {
            row_value(format!("{}, chosen when installing", part.size), theme).into_any_element()
        } else if busy {
            let wanted = changing.as_ref().map(|options| options.contains(&part.id));
            row_value(
                match (wanted, has) {
                    (Some(true), false) => "Installing",
                    (Some(false), true) => "Removing",
                    _ => "After this download",
                },
                theme,
            )
            .into_any_element()
        } else {
            let mut options = chosen.clone();
            if has {
                options.retain(|id| *id != part.id);
            } else {
                options.push(part.id.clone());
            }
            let request = Request::ChangeAddOns {
                game: game.id.clone(),
                options,
            };
            let store = cubby.store.clone();
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .when(has, |row| {
                    row.child(
                        Tag::new("Installed")
                            .tone(TagTone::Success)
                            .icon("check")
                            .build(theme),
                    )
                })
                .when(!has, |row| {
                    row.child(row_value(part.size.to_string(), theme))
                })
                .child(
                    // Each row's button needs its own id: the rows have
                    // none, so one shared id gave every button one hover
                    // and one press, and a click landed on none of them.
                    Button::new(format!(
                        "{}-add-on-{index}",
                        if has { "remove" } else { "install" }
                    ))
                    .size(ButtonSize::Small)
                    .label(if has { "Remove" } else { "Install" })
                    .build(&theme.on_card_button())
                    .debug_selector(move || format!("add-on-{index}"))
                    .on_click(move |_, _, cx| {
                        let request = request.clone();
                        store.update(cx, |store, cx| store.send(request, cx))
                    }),
                )
                .into_any_element()
        };
        ActionRow::new(part.title.clone())
            .id(format!("add-on-row-{index}"))
            .subtitle(detail)
            .suffix(action)
            .build(theme)
            .into_any_element()
    };
    let dlc: Vec<AnyElement> = options
        .parts
        .iter()
        .enumerate()
        .filter(|(_, part)| part.dlc)
        .map(|(index, part)| row(index, part))
        .collect();
    let optional: Vec<AnyElement> = options
        .parts
        .iter()
        .enumerate()
        .filter(|(_, part)| !part.dlc)
        .map(|(index, part)| row(index, part))
        .collect();
    column
        .when(!dlc.is_empty(), |column| {
            column.child(
                PreferencesGroup::new()
                    .heading("DLC you own")
                    .rows(dlc)
                    .build(theme),
            )
        })
        .when(!optional.is_empty(), |column| {
            column.child(
                PreferencesGroup::new()
                    .heading("Optional content")
                    .rows(optional)
                    .build(theme),
            )
        })
        .into_any_element()
}
