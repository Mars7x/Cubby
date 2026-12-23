//! The game page's Workshop tab (option EW): the items the account
//! subscribes to, each with when it was updated, its size and where its
//! download stands; Cubby downloads them itself. Subscribing happens on the
//! Workshop's own pages, opened in Cubby's store view.

use super::*;
use crate::store::WorkshopShown;
use crate::theme::Theme;
use crate::view::format::ago;
use crate::view::parts::status_card;
use crate::view::root::Cubby;
use cubby_core::{ByteCount, Game, Source, UnixTime};
use cubby_proto::WorkshopState;
use skaera::prelude::*;
use skaera::widgets::preferences::row_value;
use skaera::widgets::{ActionRow, Button, ButtonSize, PreferencesGroup};
use skaera::{AnyElement, Context, div, px};

pub(super) fn workshop(
    cubby: &Cubby,
    game: &Game,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let column = tab_column(page_width).debug_selector(|| "workshop".into());
    let browse = browse(game, theme, cx);
    let workshop = match cubby.store.read(cx).workshop(&game.id).cloned() {
        None | Some(WorkshopShown::Checking) => {
            return column
                .child(status_card(
                    "package",
                    "Checking the Workshop",
                    "Asking Steam which items you subscribe to.".to_owned(),
                    Some(
                        skaera::widgets::Spinner::new("workshop-checking", 18., theme.muted)
                            .into_any_element(),
                    ),
                    theme,
                ))
                .into_any_element();
        }
        Some(WorkshopShown::Failed(why)) => {
            return column
                .child(status_card(
                    "circle-alert",
                    "Couldn't check the Workshop",
                    why.to_string(),
                    None,
                    theme,
                ))
                .into_any_element();
        }
        Some(WorkshopShown::Known(None)) => {
            return column
                .child(status_card(
                    "package",
                    "No Workshop",
                    "This game has no Steam Workshop.".to_owned(),
                    None,
                    theme,
                ))
                .into_any_element();
        }
        Some(WorkshopShown::Known(Some(workshop))) => workshop,
    };
    if workshop.items.is_empty() {
        return column
            .child(status_card(
                "package",
                "Nothing subscribed",
                "Items you subscribe to in the Workshop download here.".to_owned(),
                Some(browse.into_any_element()),
                theme,
            ))
            .into_any_element();
    }
    let now = UnixTime::now();
    let rows: Vec<AnyElement> = workshop
        .items
        .iter()
        .map(|item| {
            let mut detail = format!("Updated {}", ago(Some(item.updated), now).to_lowercase());
            if item.size > 0 {
                detail.push_str(&format!(", {}", ByteCount(item.size)));
            }
            let (state, colour) = match &item.state {
                WorkshopState::Ready => ("Downloaded".to_owned(), theme.muted),
                WorkshopState::Waiting => ("Waiting".to_owned(), theme.muted),
                WorkshopState::Downloading { done, total } => (
                    match (done * 100).checked_div(*total) {
                        Some(percent) => format!("Downloading {}%", percent.min(100)),
                        None => "Downloading".to_owned(),
                    },
                    theme.accent,
                ),
                WorkshopState::Failed(_) => ("Couldn't download".to_owned(), theme.error),
                WorkshopState::NoFiles => ("No files".to_owned(), theme.muted),
            };
            let key = format!("workshop-item-{}", item.id);
            ActionRow::new(item.title.clone())
                .id(key)
                .subtitle(detail)
                .suffix(row_value(state, theme).text_color(colour))
                .build(theme)
                .into_any_element()
        })
        .collect();
    let folder = std::path::PathBuf::from(&workshop.folder);
    column
        .child(
            PreferencesGroup::new()
                .heading("Subscribed")
                .rows(rows)
                .build(theme),
        )
        .child(
            div().flex().gap(px(8.)).child(browse).child(
                Button::new("workshop-folder")
                    .size(ButtonSize::Small)
                    .label("Open folder")
                    .build(theme)
                    .debug_selector(|| "workshop-folder".into())
                    // The desktop's file manager, through Skaera.
                    .on_click(move |_, _, cx| cx.open_with_system(&folder)),
            ),
        )
        .into_any_element()
}

/// Opens the game's Workshop in Cubby's store view, to subscribe there.
fn browse(game: &Game, theme: &Theme, cx: &mut Context<'_, Cubby>) -> impl IntoElement + use<> {
    let url = format!("https://steamcommunity.com/app/{}/workshop/", game.id.key());
    Button::new("workshop-browse")
        .size(ButtonSize::Small)
        .label("Browse the Workshop")
        .build(theme)
        .debug_selector(|| "workshop-browse".into())
        .on_click(cx.listener(move |cubby, _, _, cx| {
            cubby.open_shop_at(Source::Steam, url.clone(), cx);
        }))
}
