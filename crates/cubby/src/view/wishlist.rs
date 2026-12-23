//! The wishlist (option EB): the games on the account's wishlist at a
//! service, as rows with what each costs now. Those on sale come first,
//! with the discount, the price before it and when the sale ends; the rest
//! in the user's own order, with their price. A row opens the game in
//! Cubby's store. The sidebar's Wishlist counts those on sale.

use super::format::day;
use super::root::Cubby;
use crate::theme::{Theme, size};
use cubby_core::{Source, UnixTime};
use cubby_proto::Wished;
use skaera::prelude::*;
use skaera::widgets::navigation::breakpoints::Layout;
use skaera::widgets::preferences::{column_width, parted};
use skaera::widgets::{ActionRow, PreferencesGroup};
use skaera::widgets::{StatusPage, Tag};
use skaera::{AnyElement, Context, FontWeight, ObjectFit, div, px};

/// A game's row: its picture, two lines of text, and the line between rows.
const ROW_HEIGHT: f32 = 57.;

pub(super) fn body(
    cubby: &Cubby,
    source: Source,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let Some(wished) = cubby.store.read(cx).wishlist(source).cloned() else {
        return StatusPage::new("wishlist-asking", "Asking for your wishlist")
            .icon("refresh-cw")
            .description("It shows here once the store answers.")
            .build(theme)
            .into_any_element();
    };
    if wished.is_empty() {
        return StatusPage::new("wishlist-empty", "Your wishlist is empty")
            .icon("heart")
            .description("Games you wish for in the store show here, with their prices.")
            .build(theme)
            .into_any_element();
    }
    let mut on_sale: Vec<&Wished> = wished.iter().filter(|item| item.discount > 0).collect();
    on_sale.sort_by_key(|item| std::cmp::Reverse(item.discount));
    let rest: Vec<&Wished> = wished.iter().filter(|item| item.discount == 0).collect();
    let narrow = Layout::of(page_width) == Layout::Phone;
    // Only the rows near the screen are built: a wishlist may hold hundreds.
    let rows = |part: &str, items: &[&Wished], cx: &mut Context<'_, Cubby>| {
        cubby.lazy.rows(
            format!("wishlist-{source:?}-{part}"),
            items.len(),
            skaera::widgets::LazyLayout::rows(ROW_HEIGHT),
            &cubby.page_scroll,
            |index| parted(index, row(items[index], source, narrow, theme, cx), theme),
        )
    };
    let sale_rows = rows("sale", &on_sale, cx);
    let other_rows = rows("rest", &rest, cx);
    div()
        .id("wishlist")
        .debug_selector(|| "wishlist".into())
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&cubby.page_scroll)
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w(px(column_width(page_width)))
                .pt(px(size::PAGE_TOP))
                .pb(px(size::PAGE_BOTTOM))
                .flex()
                .flex_col()
                .gap(px(size::SECTION_GAP))
                .when(!sale_rows.is_empty(), |page| {
                    page.child(
                        PreferencesGroup::new()
                            .heading("On sale")
                            .parted(sale_rows)
                            .build(theme),
                    )
                })
                .when(!other_rows.is_empty(), |page| {
                    page.child(
                        PreferencesGroup::new()
                            .heading(if on_sale.is_empty() {
                                "Your wishlist"
                            } else {
                                "Everything else"
                            })
                            .parted(other_rows)
                            .build(theme),
                    )
                }),
        )
        .into_any_element()
}

/// One game, as a row that opens it in Cubby's store: its picture, name
/// and a line (when its sale ends, else when it was added), then the
/// discount and prices. On a phone the price before the sale joins the
/// line, so the row keeps to the width.
fn row(
    item: &Wished,
    source: Source,
    narrow: bool,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let now = UnixTime::now();
    let line = match item.sale_ends {
        Some(ends) if item.discount > 0 => format!("Until {}", day(ends, now)),
        _ => format!("Added {}", day(item.added, now).to_lowercase_first()),
    };
    let line = match (&item.was, narrow) {
        (Some(was), true) => format!("Was {was}, {}", line.to_lowercase_first()),
        _ => line,
    };
    // nothing-custom: game-art, the game's picture clipped to its card.
    let picture = div()
        .flex_none()
        .w(px(if narrow { 64. } else { 92. }))
        .h(px(34.))
        .rounded(px(6.))
        .overflow_hidden()
        .bg(theme.fill)
        .children(item.picture.clone().map(|path| {
            let id = format!("wished-picture-{}", item.game.key());
            super::motion::picture(skaera::SharedString::from(id), path, 92.)
                .size_full()
                .object_fit(ObjectFit::Cover)
        }));
    let key = format!("wished-{}", item.game.key());
    let page = item.store_page.clone();
    ActionRow::new(item.title.clone())
        .id(key)
        .subtitle(line)
        .prefix(picture)
        // The sale in the accent's tint, beside the price.
        .when(item.discount > 0, |row| {
            row.suffix(Tag::sale(format!("−{}%", item.discount)).build(theme))
        })
        .when(!narrow, |row| {
            row.suffixes(item.was.clone().map(|was| {
                div()
                    .text_color(theme.muted)
                    .font_weight(FontWeight::NORMAL)
                    .line_through()
                    .child(was)
            }))
        })
        .suffix(
            div()
                .min_w(px(if narrow { 0. } else { 56. }))
                .text_right()
                .child(
                    item.price
                        .clone()
                        .unwrap_or_else(|| "Not out yet".to_owned()),
                ),
        )
        .on_click(cx.listener(move |cubby, _, _, cx| cubby.open_shop_at(source, page.clone(), cx)))
        .build(theme)
        .into_any_element()
}

/// Text with its first letter lower-cased ("today" for "Today"), as a day
/// reads mid-sentence; a month's name keeps its capital.
trait LowerFirst {
    fn to_lowercase_first(&self) -> String;
}

impl LowerFirst for String {
    fn to_lowercase_first(&self) -> String {
        match self.as_str() {
            "Today" | "Yesterday" => self.to_lowercase(),
            _ => self.clone(),
        }
    }
}
