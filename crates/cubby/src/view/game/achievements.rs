//! The game page's Achievements tab (decision 0014).

use super::*;
use crate::store::AchievementsState;
use crate::theme::Theme;
use crate::view::format::day;
use crate::view::parts::icon;
use crate::view::parts::{readable, status_card};
use crate::view::root::Cubby;
use cubby_core::{Game, UnixTime};
use cubby_proto::Achievement;
use skaera::prelude::*;
use skaera::widgets::{ActionRow, Button, ButtonSize, PreferencesGroup, ProgressBar};
use skaera::{AnyElement, Context, FontWeight, ObjectFit, div, px};

/// The Achievements tab (option AB, from mockups): progress, then the
/// unlocked ones newest first, then the locked ones, rarest last. Hidden
/// ones stay hidden until unlocked.
/// An achievement's row as most are: one line of description, and the line
/// between rows.
const ROW_HEIGHT: f32 = 65.;

pub(super) fn achievements(
    cubby: &Cubby,
    game: &Game,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let column = tab_column(page_width).debug_selector(|| "achievements".into());
    let state = cubby.store.read(cx).achievements(&game.id).cloned();
    let service = cubby.store.read(cx).service_name(game.id.source());
    let list = match state {
        None | Some(AchievementsState::Checking) => {
            return column
                .child(status_card(
                    "trophy",
                    "Checking achievements",
                    format!("Asking {service} which achievements this game has, and which you've unlocked."),
                    Some(
                        skaera::widgets::Spinner::new("achievements-checking", 18., theme.muted)
                            .into_any_element(),
                    ),
                    theme,
                ))
                .into_any_element();
        }
        Some(AchievementsState::Failed(why)) => {
            let id = game.id.clone();
            let retry = Button::new("achievements-retry")
                .size(ButtonSize::Small)
                .label("Try again")
                .build(theme)
                .debug_selector(|| "achievements-retry".into())
                .on_click(cx.listener(move |cubby, _, _, cx| {
                    let id = id.clone();
                    cubby
                        .store
                        .update(cx, |store, cx| store.recheck_achievements(id, cx));
                }));
            return column
                .child(status_card(
                    "circle-alert",
                    "Couldn't load achievements",
                    why,
                    Some(retry.into_any_element()),
                    theme,
                ))
                .into_any_element();
        }
        Some(AchievementsState::Known(list)) => list,
    };
    let Some(list) = list.filter(|list| !list.list.is_empty()) else {
        return column
            .child(status_card(
                "trophy",
                "No achievements",
                format!("This game has none on {service}."),
                None,
                theme,
            ))
            .into_any_element();
    };
    // Gold reads on the dark palette and over art; deeper on the light one.
    let gold: skaera::Hsla = if theme.text.l > 0.5 {
        skaera::rgb(0xe8c07a).into()
    } else {
        skaera::rgb(0x9a6a1a).into()
    };
    let total = list.list.len();
    let (mut unlocked, mut locked): (Vec<&Achievement>, Vec<&Achievement>) =
        list.list.iter().partition(|item| item.unlocked.is_some());
    unlocked.sort_by_key(|item| std::cmp::Reverse(item.unlocked));
    locked.sort_by(|a, b| {
        let rarity = |item: &Achievement| item.rarity.unwrap_or(-1.);
        rarity(b).total_cmp(&rarity(a))
    });
    let xp_total: u32 = list.list.iter().map(|item| item.xp).sum();
    let xp_have: u32 = unlocked.iter().map(|item| item.xp).sum();
    let percent = (unlocked.len() * 100 + total / 2) / total;

    let progress = {
        let (heading, detail) = if list.progress_known {
            (
                format!("{} of {total} unlocked", unlocked.len()),
                if xp_total > 0 {
                    format!("{} of {} XP", grouped(xp_have), grouped(xp_total))
                } else {
                    String::new()
                },
            )
        } else {
            (
                format!("{total} achievements"),
                format!("Sign in to {service} to see which you've unlocked."),
            )
        };
        // A row saying how many, the trophy before it, and a bar in gold
        // under it filling as far as they go.
        let row = ActionRow::new(heading)
            .id("achievements-summary")
            .subtitle(detail)
            .prefix(icon("trophy", 26., gold))
            .when(list.progress_known, |row| row.value(format!("{percent}%")))
            .build(theme);
        let bar = list.progress_known.then(|| {
            div().pb(px(16.)).child(
                ProgressBar::new(percent as f32 / 100.)
                    .label("Achievements unlocked")
                    .fill(gold)
                    .build(theme),
            )
        });
        PreferencesGroup::new()
            .parted([div().child(row).children(bar).into_any_element()])
            .build(theme)
            .debug_selector(|| "achievements-progress".into())
    };

    let now = UnixTime::now();
    let row = |item: &Achievement| {
        let concealed = item.hidden && item.unlocked.is_none();
        let picture: AnyElement = match (&item.icon, concealed) {
            (Some(path), false) => super::super::motion::picture(
                skaera::SharedString::from(format!("icon-{}", item.id)),
                path,
                44.,
            )
            .size(px(44.))
            .flex_none()
            .rounded(px(9.))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
            // Without its picture, or hidden: a mark in its place.
            _ => div()
                .size(px(44.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted)
                .font_weight(FontWeight::BOLD)
                .when(concealed, |tile| {
                    tile.text_size(skaera::widgets::text::TITLE_3.px())
                        .child("?")
                })
                .when(!concealed, |tile| {
                    tile.child(icon(
                        if item.unlocked.is_some() {
                            "trophy"
                        } else {
                            "lock"
                        },
                        20.,
                        theme.muted,
                    ))
                })
                .into_any_element(),
        };
        let (title, description) = if concealed {
            (
                "Hidden achievement".to_owned(),
                "Keep playing to find out".to_owned(),
            )
        } else {
            (item.title.clone(), item.description.clone())
        };
        let rare = item.unlocked.is_some() && item.rarity.is_some_and(|rarity| rarity < 5.);
        let rarity = item.rarity.filter(|_| !concealed).map(|rarity| {
            div()
                .text_size(skaera::widgets::text::CAPTION.px())
                .text_color(if rare { gold } else { theme.muted })
                .font_weight(if rare {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .child(format!("{} of players", percentage(rarity)))
        });
        let when = item.unlocked.filter(|when| when.0 > 0).map(|when| {
            div()
                .text_size(skaera::widgets::text::CAPTION.px())
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(day(when, now))
        });
        let id = item.id.clone();
        let words = [
            Some(title.clone()),
            Some(description.clone()).filter(|words| !words.is_empty()),
            item.rarity
                .filter(|_| !concealed)
                .map(|rarity| format!("{} of players", percentage(rarity))),
            Some(match item.unlocked {
                Some(when) if when.0 > 0 => format!("Unlocked {}", day(when, now)),
                Some(_) => "Unlocked".to_owned(),
                None => "Locked".to_owned(),
            }),
        ];
        let words = words.into_iter().flatten().collect::<Vec<_>>().join(". ");
        readable(format!("achievement-{id}"), words)
            .role(skaera::Role::ListItem)
            .debug_selector(move || format!("achievement-{id}"))
            .min_h(px(64.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(14.))
            .when(item.unlocked.is_none(), |row| row.opacity(0.65))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if concealed { theme.muted } else { theme.text })
                            .child(title),
                    )
                    .when(!description.is_empty(), |text| {
                        text.child(
                            div()
                                .text_size(skaera::widgets::text::CAPTION.px())
                                .text_color(theme.muted)
                                .font_weight(FontWeight::NORMAL)
                                .child(description),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(3.))
                    .children(rarity)
                    .children(when),
            )
            .into_any_element()
    };
    let group = |heading: &'static str, note: &'static str, items: &[&Achievement]| {
        // Only the rows near the screen are built: a game may have hundreds.
        let rows = cubby.lazy.rows(
            format!("achievements-{}-{heading}", game.id),
            items.len(),
            skaera::widgets::LazyLayout::rows(ROW_HEIGHT),
            &cubby.page_scroll,
            |index| {
                div()
                    .when(index > 0, |line| line.border_t_1().border_color(theme.rule))
                    .child(row(items[index]))
                    .into_any_element()
            },
        );
        PreferencesGroup::new()
            .heading(heading)
            .description(note)
            .parted(rows)
            .build(theme)
            .debug_selector(move || format!("section-{heading}"))
    };
    column
        .child(progress)
        .when(!unlocked.is_empty(), |column| {
            column.child(group("Unlocked", "Newest first", &unlocked))
        })
        .when(!locked.is_empty(), |column| {
            column.child(group(
                if list.progress_known {
                    "Locked"
                } else {
                    "All achievements"
                },
                "Rarest last",
                &locked,
            ))
        })
        .into_any_element()
}

/// A share of players: "12.5%", "4%", "0.1%".
pub(super) fn percentage(rarity: f32) -> String {
    let rounded = (rarity * 10.).round() / 10.;
    if rounded.fract() == 0. {
        format!("{rounded:.0}%")
    } else {
        format!("{rounded:.1}%")
    }
}

/// A number with its thousands grouped: "1,150".
pub(super) fn grouped(number: u32) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
