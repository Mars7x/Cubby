//! The game page's News tab (option EV): a Steam game's own posts, newest
//! first, patch notes marked; each long one shows its start until opened.

use super::*;
use crate::store::NewsState;
use crate::theme::Theme;
use crate::view::format::ago;
use crate::view::parts::{heading, readable, status_card};
use crate::view::root::Cubby;
use cubby_core::{Game, UnixTime};
use cubby_proto::NewsBlock;
use skaera::prelude::*;
use skaera::widgets::{Button, ButtonSize, PreferencesGroup};
use skaera::widgets::{Tag, TagTone};
use skaera::{AnyElement, Context, FontWeight, div, px};

/// How many blocks of a post show until it's opened.
const START: usize = 6;

pub(super) fn news(
    cubby: &Cubby,
    game: &Game,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let column = tab_column(page_width).debug_selector(|| "news".into());
    let posts = match cubby.store.read(cx).news(&game.id).cloned() {
        None | Some(NewsState::Checking) => {
            return column
                .child(status_card(
                    "news",
                    "Checking the news",
                    "Asking Steam for this game's posts.".to_owned(),
                    Some(
                        skaera::widgets::Spinner::new("news-checking", 18., theme.muted)
                            .into_any_element(),
                    ),
                    theme,
                ))
                .into_any_element();
        }
        Some(NewsState::Failed(why)) => {
            return column
                .child(status_card(
                    "circle-alert",
                    "Couldn't get the news",
                    why.to_string(),
                    None,
                    theme,
                ))
                .into_any_element();
        }
        Some(NewsState::Known(posts)) if posts.is_empty() => {
            return column
                .child(status_card(
                    "news",
                    "No news yet",
                    "Its developer hasn't posted on Steam.".to_owned(),
                    None,
                    theme,
                ))
                .into_any_element();
        }
        Some(NewsState::Known(posts)) => posts,
    };
    let now = UnixTime::now();
    let cards = posts.into_iter().enumerate().map(|(index, post)| {
        let open = cubby.news_open.contains(&post.url);
        let long = post.blocks.len() > START;
        let shown = if open || !long {
            post.blocks.len()
        } else {
            START
        };
        let blocks = post.blocks.iter().take(shown).enumerate();
        let blocks = blocks.map(|(at, block)| match block {
            NewsBlock::Heading(text) => heading(format!("news-{index}-{at}"), 3, text.clone())
                .pt(px(6.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text.clone())
                .into_any_element(),
            NewsBlock::Paragraph(text) => readable(format!("news-{index}-{at}"), text.clone())
                .text_color(theme.text.opacity(0.85))
                .font_weight(FontWeight::NORMAL)
                .line_height(skaera::relative(1.5))
                .child(text.clone())
                .into_any_element(),
            NewsBlock::Item(text) => readable(format!("news-{index}-{at}"), text.clone())
                .flex()
                .gap(px(10.))
                .text_color(theme.text.opacity(0.85))
                .font_weight(FontWeight::NORMAL)
                .line_height(skaera::relative(1.5))
                // A list's bullet, in the muted colour.
                .child(div().flex_none().text_color(theme.muted).child("\u{2022}"))
                .child(div().flex_1().min_w_0().child(text.clone()))
                .into_any_element(),
        });
        let url = post.url.clone();
        let post_body = div()
            .id(("news-post", index))
            .debug_selector(move || format!("news-post-{index}"))
            .py(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                readable(format!("news-{index}-when"), ago(Some(post.date), now))
                    .text_size(skaera::widgets::text::CAPTION.px())
                    .text_color(theme.muted)
                    .font_weight(FontWeight::NORMAL)
                    .child(ago(Some(post.date), now)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        heading(format!("news-{index}-title"), 2, post.title.clone())
                            .text_size(skaera::widgets::text::TITLE_4.px())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(post.title.clone()),
                    )
                    .children(
                        post.patch_notes
                            .then(|| Tag::new("Patch notes").tone(TagTone::Accent).build(theme)),
                    ),
            )
            .children(blocks)
            .children(long.then(|| {
                // Its own row, so the pill keeps its width.
                div().flex().child(
                    Button::new(format!("news-more-{index}"))
                        .size(ButtonSize::Small)
                        .label(if open { "Show less" } else { "Show all" })
                        .build(theme)
                        .debug_selector(move || format!("news-more-{index}"))
                        .on_click(cx.listener(move |cubby, _, _, cx| {
                            if !cubby.news_open.remove(&url) {
                                cubby.news_open.insert(url.clone());
                            }
                            cx.notify();
                        })),
                )
            }));
        // Each post on a card of its own.
        PreferencesGroup::new()
            .parted([post_body.into_any_element()])
            .build(theme)
            .into_any_element()
    });
    column.children(cards).into_any_element()
}
