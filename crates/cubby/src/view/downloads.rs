//! The downloads page (chosen from mockups as option V): the job running
//! now as a banner over its game's colours, then what's up next and what
//! has finished, each a grouped list; Finished has Clear.
//!
//! Pause, Resume, Cancel, Move up, Remove and dragging a queued job send
//! requests to `cubbyd`, and the page changes when its events arrive. The
//! speed limit is the same preference as on Settings.

use super::format::ago;
use super::parts::{artwork_radius, cover_shadow, icon};
use super::root::Cubby;
use super::settings_page::{speed_limit_label, speed_limit_rows};
use crate::store::{Store, UpdatesCheck};
use crate::theme::Theme;
use cubby_core::{
    ByteCount, Game, InstallState, Job, JobId, JobKind, JobState, ProgressPhase, UnixTime,
};
use skaera::prelude::*;
use skaera::widgets::collections::drop_glow;

use skaera::widgets::{ActionRow, StatusPage};
use skaera::widgets::{Button, ButtonSize, PreferencesGroup, ProgressRow, ProgressState};
use skaera::{
    AnyElement, Context, Entity, FontWeight, ImageSource, ObjectFit, SharedString, div, img, px,
};

fn waiting_jobs(store: &Store) -> impl Iterator<Item = &Job> {
    let current = store.current_job().map(|job| job.id);
    store
        .jobs()
        .iter()
        .filter(move |job| !job.state.is_over() && Some(job.id) != current)
}

/// The page's body: an empty state, or the current job, the queue and the
/// finished jobs.
pub(super) fn body(
    cubby: &Cubby,
    page_width: f32,
    window: &skaera::Window,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let narrow = page_width < 560.;
    let store = cubby.store.read(cx);
    let current = store.current_job().cloned();
    let waiting: Vec<Job> = waiting_jobs(store).cloned().collect();
    let over: Vec<Job> = store
        .jobs()
        .iter()
        .filter(|job| job.state.is_over())
        .cloned()
        .collect();
    let handle = cubby.store.clone();
    // Leaving rows can remain mounted briefly. Derive each neighbour
    // from the service's queue, never an animation index.
    let previous: std::collections::HashMap<_, _> = waiting
        .windows(2)
        .map(|pair| (pair[1].id, pair[0].id))
        .collect();
    // The current game's colours behind its banner, as its page has them.
    let art = current.as_ref().and_then(|job| {
        let game = job
            .kind
            .game()
            .and_then(|id| cubby.store.read(cx).game(id))?;
        let path = game.art.hero.clone().or_else(|| game.art.cover.clone())?;
        cubby.art(&path, cx)
    });
    // Rows join and leave the lists rather than pop in and out.
    let animate = super::motion::animate(cx);
    let joining = [
        cubby
            .queue_rows
            .borrow_mut()
            .sync(waiting.iter().map(|job| (job.id, job.clone())), animate),
        cubby
            .finished_rows
            .borrow_mut()
            .sync(over.iter().map(|job| (job.id, job.clone())), animate),
        // Each section as a whole: it closes with its last row, its heading
        // and card going too, rather than vanishing once that row has.
        cubby
            .queue_section
            .borrow_mut()
            .sync((!waiting.is_empty()).then_some(((), ())), animate),
        cubby
            .finished_section
            .borrow_mut()
            .sync((!over.is_empty()).then_some(((), ())), animate),
    ];
    if joining.contains(&true) {
        super::motion::next_frame(window);
    }
    let store = cubby.store.read(cx);
    // Updates waiting to be asked for (games that don't update on their
    // own): here, where updates are, rather than as a library filter.
    let mut updates: Vec<Game> = store
        .games()
        .into_iter()
        .filter(|game| {
            game.install
                .installation()
                .is_some_and(|installation| installation.update.is_some())
                && store.features(game.id.source()).install
                && store.job_for(&game.id).is_none()
        })
        .cloned()
        .collect();
    updates.sort_by(|a, b| a.title.cmp(&b.title));
    // Nothing left, and nothing still closing (Clear emptying the page
    // closes Finished first): the empty page, fading in.
    let closing = cubby.queue_section.borrow().rows().next().is_some()
        || cubby.finished_section.borrow().rows().next().is_some();
    if store.jobs().is_empty() && updates.is_empty() && !closing {
        return super::motion::appear(
            "downloads-empty",
            (),
            StatusPage::new("downloads-empty-page", "Nothing is downloading")
                .icon("download")
                .description(
                    "Installs and updates queue here, and keep going after the window closes.",
                )
                .child(check_updates(
                    &handle,
                    store.updates_check(),
                    false,
                    false,
                    "check-updates-empty",
                    theme,
                ))
                .build(theme),
        )
        .seconds(super::motion::LOAD)
        .into_any_element();
    }
    let banner = current.map(|job| banner(&job, art.as_deref(), narrow, store, &handle, theme));
    let queued: Vec<AnyElement> = cubby
        .queue_rows
        .borrow()
        .rows()
        .map(|row| {
            super::motion::gap(
                &row,
                queue_row(
                    row.value,
                    previous.get(&row.value.id).copied(),
                    store,
                    &handle,
                    theme,
                    cx,
                ),
            )
        })
        .collect();
    let finished_rows = cubby.finished_rows.borrow();
    let finished: Vec<AnyElement> = finished_rows
        .rows()
        .map(|row| super::motion::gap(&row, over_row(row.value, store, &handle, theme, cx)))
        .collect();
    let games = |count: usize| {
        if count == 1 {
            "1 game".to_owned()
        } else {
            format!("{count} games")
        }
    };
    let clear = {
        let handle = handle.clone();
        let ids: Vec<JobId> = over.iter().map(|job| job.id).collect();
        Button::new("clear-finished")
            .flat()
            .size(ButtonSize::Small)
            .label("Clear")
            .build(theme)
            .debug_selector(|| "clear-finished".into())
            .on_click(move |_, _, cx| {
                handle.update(cx, |store, cx| {
                    for id in &ids {
                        store.cancel(*id, cx);
                    }
                })
            })
    };

    // Each section, as drawn: here, or on its way.
    let (queue_sections, finished_sections) = (
        cubby.queue_section.borrow(),
        cubby.finished_section.borrow(),
    );
    let (queue_section, finished_section) = (
        queue_sections.rows().next(),
        finished_sections.rows().next(),
    );
    super::parts::page(
        "downloads",
        &cubby.page_scroll,
        super::parts::column(page_width)
            .children(banner)
            .children(updates_section(&updates, &handle, theme))
            .children(queue_section.map(|row| {
                let count = games(queued.len().max(1));
                super::motion::gap(&row, section("Up next", count, None, queued, theme))
            }))
            .children(finished_section.map(|row| {
                super::motion::gap(
                    &row,
                    section(
                        "Finished",
                        String::new(),
                        Some(clear.into_any_element()),
                        finished,
                        theme,
                    ),
                )
            })),
    )
    .into_any_element()
}

/// The header's right-hand side on this page: the speed limit and Pause all,
/// in their shortest forms when `narrow` (the limit's value alone, Pause all
/// as an icon).
pub(super) fn header_actions(
    cubby: &Cubby,
    narrow: bool,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> impl IntoElement {
    let store = cubby.store.read(cx);
    let pausable: Vec<_> = store
        .jobs()
        .iter()
        .filter(|job| matches!(job.state, JobState::Running(_) | JobState::Queued))
        .map(|job| job.id)
        .collect();
    // The limit is a preference; it shows once they've loaded.
    let limit = store
        .preferences()
        .map(|preferences| preferences.speed_limit);
    let handle = cubby.store.clone();
    let phone = cubby.phone();
    let check = check_updates(
        &handle,
        store.updates_check(),
        narrow,
        phone,
        "check-updates",
        theme,
    )
    .into_any_element();
    let limit = limit.map(|limit| {
        let rows = speed_limit_rows(limit);
        let label = match limit {
            _ if narrow => speed_limit_label(limit),
            None => "Limit: none".to_owned(),
            Some(_) => format!("Limit: {}", speed_limit_label(limit)),
        };
        let button = super::menu::button("downloads-limit", cubby, cx)
            .menu(super::menu::menu_of(&rows, cx.entity().downgrade()))
            .menu_label("Download speed limit")
            .min_width(220.)
            .palette(theme);
        if narrow {
            let button = button.icon("gauge").label("Download speed limit");
            if phone {
                button.mobile_header()
            } else {
                button
            }
        } else {
            button
                .label(label)
                .wrap(|button| button.h(px(36.)).aria_label("Download speed limit"))
        }
        .into_any_element()
    });
    let pause = (!pausable.is_empty()).then(|| {
        let button = if narrow {
            let button = Button::new("pause-all");
            if phone {
                button.mobile_header()
            } else {
                button.flat()
            }
            .size(ButtonSize::Icon)
            .icon("pause")
            .label("Pause all")
            .build(theme)
        } else {
            Button::new("pause-all")
                .size(ButtonSize::Small)
                .label("Pause all")
                .build(theme)
                .h(px(36.))
        };
        button
            .debug_selector(|| "pause-all".into())
            .on_click(move |_, _, cx| {
                handle.update(cx, |store, cx| {
                    for job in &pausable {
                        store.pause(*job, cx);
                    }
                })
            })
            .into_any_element()
    });
    let buttons = [check].into_iter().chain(limit).chain(pause);
    super::parts::side_by_side("downloads-buttons", phone, buttons)
}

/// "Check for updates": asks every store now, rather than at its hourly
/// check, saying "Checking…" until they've answered and "Up to date" for a
/// moment if nothing has an update. As an icon when `narrow`, with press
/// feedback on a `phone`.
fn check_updates(
    handle: &Entity<Store>,
    check: UpdatesCheck,
    narrow: bool,
    phone: bool,
    id: &'static str,
    theme: &Theme,
) -> impl IntoElement {
    let label = match check {
        UpdatesCheck::Idle => "Check for updates",
        UpdatesCheck::Checking => "Checking…",
        UpdatesCheck::UpToDate => "Up to date",
    };
    let button = if narrow {
        let button = Button::new(id);
        if phone {
            button.mobile_header()
        } else {
            button.flat()
        }
        .size(ButtonSize::Icon)
        .icon("refresh-cw")
        .label(label)
        .build(theme)
    } else {
        Button::new(id)
            .size(ButtonSize::Small)
            .label(label)
            .build(theme)
            .h(px(36.))
    };
    let handle = handle.clone();
    button
        // How it goes is read out.
        .when(!matches!(check, UpdatesCheck::Idle), |button| {
            button.aria_live(skaera::Live::Polite)
        })
        .debug_selector(move || id.into())
        .on_click(move |_, _, cx| handle.update(cx, |store, cx| store.check_updates(cx)))
}

/// What a job acts on, for its row: the game (title and cover), or for a
/// runner download its name.
fn subject<'a>(job: &'a Job, store: &'a Store) -> (SharedString, Option<&'a Game>) {
    match &job.kind {
        JobKind::Runner { name } => (name.clone().into(), None),
        kind => {
            let game = kind.game().and_then(|id| store.game(id));
            let title = game.map_or_else(
                || kind.game().map(|id| id.to_string()).unwrap_or_default(),
                |game| game.title.clone(),
            );
            (title.into(), game)
        }
    }
}

/// A game's cover, `width` wide at 3:4, or a filled placeholder.
fn thumb(game: Option<&Game>, width: f32, theme: &Theme) -> AnyElement {
    // nothing-custom: game-art, a cover clipped to its card.
    let frame = div()
        .flex_none()
        .w(px(width))
        .h(px(width * 4. / 3.))
        .rounded(artwork_radius(width))
        .bg(theme.fill);
    match game.and_then(|game| game.art.cover.as_ref()) {
        Some(path) => frame
            .child(
                super::motion::picture(
                    skaera::SharedString::from(format!("thumb-{}", path.display())),
                    path,
                    width,
                )
                .size_full()
                .rounded(artwork_radius(width))
                .object_fit(ObjectFit::Cover),
            )
            .into_any_element(),
        // A runner, or a game without a cover.
        None => frame
            .flex()
            .items_center()
            .justify_center()
            .child(icon(
                if game.is_some() { "gamepad" } else { "runners" },
                (width * 0.5).min(24.),
                theme.muted,
            ))
            .into_any_element(),
    }
}

/// The job running now (or paused at the front), as a banner over its
/// game's key art, blurred (option DD, from mockups):
/// cover, where it's going, the title, a bar, then how far, the size done,
/// speed and time left, with Pause or Resume and Cancel.
fn banner(
    job: &Job,
    art: Option<&super::key_art::Art>,
    narrow: bool,
    store: &Store,
    handle: &Entity<Store>,
    theme: &Theme,
) -> AnyElement {
    let (title, game) = subject(job, store);
    let (progress, paused) = match job.state {
        JobState::Running(progress) => (progress, false),
        JobState::Paused(progress) => (progress, true),
        _ => return div().into_any_element(),
    };
    // Over the art's colours, fills are shades of the text, as on its page.
    let over = theme.over_art();
    let banner = art.and_then(|art| art.banner.clone());
    let theme = if banner.is_some() { &over } else { theme };
    // Getting ready (the build's file list on its way), there's nothing to
    // count yet: no share, no sizes, and a spinner instead of a number,
    // so it never reads as done or stuck.
    let ready = progress.counting();
    let fraction = progress.fraction();
    let action = if ready {
        verb(&job.kind, progress.phase).to_owned()
    } else {
        format!("Getting ready to {}", plan(&job.kind).to_lowercase())
    };
    // Where it's going, only where it's going somewhere: installing or
    // moving ("Installing to games"). An update, a repair or an
    // uninstall stays where the game is ("Updating to games" read wrong).
    let going = matches!(job.kind, JobKind::Install { .. } | JobKind::Move { .. });
    let doing = match drive_name(job, game).filter(|_| going) {
        _ if paused => "Paused".to_owned(),
        Some(drive) => format!("{action} to {drive}"),
        None => action,
    };
    let id = job.id;
    let (pause, cancel) = (handle.clone(), handle.clone());
    let remaining = progress.total.saturating_sub(progress.done);
    let figure = |strong: String, rest: &'static str| {
        div()
            .flex()
            .gap(px(4.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(strong))
            .child(
                div()
                    .text_color(theme.muted)
                    .font_weight(FontWeight::NORMAL)
                    .child(rest),
            )
    };
    let size_done = if ready {
        div()
            .flex()
            .gap(px(4.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(progress.done.to_string()),
            )
            .child(
                div()
                    .text_color(theme.muted)
                    .font_weight(FontWeight::NORMAL)
                    .child(format!("of {}", progress.total)),
            )
    } else {
        div()
            .text_color(theme.muted)
            .font_weight(FontWeight::NORMAL)
            .child(match job.kind {
                JobKind::Install { .. } | JobKind::Update { .. } => {
                    match job.kind.game().and_then(|id| store.service(id.source())) {
                        Some(service) => {
                            format!("Getting the game’s file list from {}", service.name)
                        }
                        None => "Getting the game’s file list".to_owned(),
                    }
                }
                _ => "Getting ready".to_owned(),
            })
    };
    let moving = ready && !paused && progress.network_per_second.0 > 0;
    let speed = moving.then(|| figure(format!("{}/s", progress.network_per_second), ""));
    let left = moving.then(|| figure(time_left(remaining, progress.network_per_second), "left"));
    // How far, first of the figures; a spinner while there's nothing to
    // count yet.
    let amount: Option<AnyElement> = if ready {
        Some(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{:.0}%", fraction * 100.))
                .into_any_element(),
        )
    } else if paused {
        None
    } else {
        Some(skaera::widgets::Spinner::new("now-preparing", 14., theme.text).into_any_element())
    };

    // nothing-custom: game-art, the job's card is the game's key art,
    // blurred, with its cover on it.
    div()
        .debug_selector(|| "now".into())
        .relative()
        .overflow_hidden()
        .rounded(px(skaera::widgets::style::radius::SURFACE))
        .when(banner.is_none(), |card| card.bg(theme.sidebar))
        // The game's key art, blurred and washed darkest on the left where
        // the text is: one layer, so the rounded edge shows no ring.
        .children(banner.map(|banner| {
            div().absolute().inset_0().child(
                img(ImageSource::Render(banner))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
        }))
        .child(
            div()
                .relative()
                .p(px(if narrow { 16. } else { 20. }))
                .flex()
                .items_center()
                .gap(px(if narrow { 14. } else { 18. }))
                .child({
                    let width = if narrow { 54. } else { 66. };
                    div()
                        .flex_none()
                        .rounded(artwork_radius(width))
                        .shadow(vec![cover_shadow(theme)])
                        .child(thumb(game, width, theme))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(skaera::widgets::text::CAPTION.px())
                                        .text_color(theme.muted)
                                        .font_weight(FontWeight::NORMAL)
                                        .child(doing),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(skaera::widgets::text::TITLE_4.px())
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title),
                                ),
                        )
                        .child(bar(
                            skaera::ElementId::Name(format!("download-bar-{}", job.id.0).into()),
                            fraction,
                            8.,
                            theme,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_x(px(18.))
                                .gap_y(px(8.))
                                .text_size(skaera::widgets::text::SECONDARY.px())
                                .children(amount)
                                .child(size_done)
                                .children(speed)
                                .children(left)
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .child(
                                            Button::new("now-toggle")
                                                .circular()
                                                .size(ButtonSize::Small)
                                                .icon(if paused { "play" } else { "pause" })
                                                .label(if paused { "Resume" } else { "Pause" })
                                                .build(theme)
                                                .debug_selector(move || "now-toggle".into())
                                                .on_click(move |_, _, cx| {
                                                    pause.update(cx, |store, cx| {
                                                        if paused {
                                                            store.resume(id, cx)
                                                        } else {
                                                            store.pause(id, cx)
                                                        }
                                                    })
                                                }),
                                        )
                                        .child(
                                            Button::new("now-cancel")
                                                .circular()
                                                .size(ButtonSize::Small)
                                                .icon("close")
                                                .label("Cancel")
                                                .build(theme)
                                                .debug_selector(move || "now-cancel".into())
                                                .on_click(move |_, _, cx| {
                                                    cancel.update(cx, |store, cx| {
                                                        store.cancel(id, cx)
                                                    })
                                                }),
                                        ),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

/// Where a job puts its game, as the drive's name: "Home" for the home
/// folder, else the folder a drive is mounted on (`/run/media/me/games` is
/// "games").
fn drive_name(job: &Job, game: Option<&Game>) -> Option<String> {
    let path = match &job.kind {
        JobKind::Install { path, .. } => path.clone(),
        JobKind::Update { .. } | JobKind::Verify { .. } => {
            game?.install.installation()?.path.clone()
        }
        _ => return None,
    };
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if home.as_deref().is_some_and(|home| path.starts_with(home)) {
        return Some("Home".to_owned());
    }
    for place in ["/run/media", "/media", "/mnt", "/var/mnt"] {
        if let Ok(rest) = path.strip_prefix(place) {
            // `/run/media/USER/NAME`, `/media/USER/NAME` or `/mnt/NAME`.
            let parts: Vec<_> = rest.components().collect();
            let index = if place.ends_with("media") { 1 } else { 0 };
            return parts
                .get(index)
                .map(|part| part.as_os_str().to_string_lossy().into_owned());
        }
    }
    None
}

/// A queued job and its title for the preview. Only the service can commit
/// a reorder, asynchronously. OrderedRows requires synchronous moves, so
/// use Skaera's drag source and drop target with a stable id instead.
///
/// Skaera's own drag and drop within the window: the row is the drag source
/// (`on_drag`) and every row a drop target (`on_drop`).
#[derive(Clone)]
struct DraggedJob {
    id: JobId,
    title: SharedString,
}

/// What follows the pointer while a job is dragged: a slim copy of its
/// row, as Skaera's drag icon, saying what a drop does.
struct DragPreview(SharedString);

impl Render for DragPreview {
    fn render(&mut self, _: &mut skaera::Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let card = div()
            .size_full()
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .bg(theme.surface)
            .text_color(theme.text)
            .font_weight(FontWeight::MEDIUM)
            .child(icon("grip", 16., theme.muted))
            .child(div().min_w_0().truncate().child(self.0.clone()));
        skaera::widgets::DragIcon::new(card, (280., 44.))
            .label("Move in the queue")
            .build(theme)
    }
}

/// Where a job dragged from `from` and dropped on the row at `onto` goes, as
/// the job it then sits before (`None` for the end), or nothing if it stays.
///
/// Dropped on a row below, it goes after that row; on a row above, before
/// it, so the job lands where the pointer is.
fn drop_before(order: &[JobId], from: JobId, onto: JobId) -> Option<Option<JobId>> {
    use std::cmp::Ordering;
    let from = order.iter().position(|&id| id == from)?;
    let onto = order.iter().position(|&id| id == onto)?;
    match from.cmp(&onto) {
        Ordering::Equal => None,
        Ordering::Less => Some(order.get(onto + 1).copied()),
        Ordering::Greater => Some(Some(order[onto])),
    }
}

fn queue_row(
    job: &Job,
    before: Option<JobId>,
    store: &Store,
    handle: &Entity<Store>,
    theme: &Theme,
    cx: &skaera::App,
) -> AnyElement {
    let (title, game) = subject(job, store);
    let id = job.id;
    let (up, remove, dropped, resume) = (
        handle.clone(),
        handle.clone(),
        handle.clone(),
        handle.clone(),
    );
    let dragged = DraggedJob {
        id,
        title: title.clone(),
    };
    let paused = matches!(job.state, JobState::Paused(_));
    let detail = match job.state {
        JobState::Paused(progress) if progress.total.0 > 0 => {
            format!("Paused at {} of {}", progress.done, progress.total)
        }
        JobState::Paused(_) => "Paused".to_owned(),
        // The service holds back what changes a game's files while it's
        // played (`Service::waits_for_play`); install isn't one.
        JobState::Queued
            if !matches!(job.kind, JobKind::Install { .. })
                && job.kind.game().is_some_and(|game| store.is_running(game)) =>
        {
            "Waits until you stop playing".to_owned()
        }
        _ => format!("Waiting to {}", plan(&job.kind).to_lowercase()),
    };
    let selector = format!("queued-{}", id.0);
    let mut row = ProgressRow::new(SharedString::from(selector), title)
        .detail(detail)
        .state(match job.state {
            JobState::Paused(progress) => ProgressState::Paused(progress.fraction()),
            _ => ProgressState::Waiting,
        })
        .prefix(thumb(game, 30., theme));
    row = if paused {
        row.suffix(
            Button::new("resume-queued")
                .circular()
                .size(ButtonSize::Small)
                .icon("play")
                .label("Resume")
                .build(theme)
                .debug_selector(move || "resume-queued".into())
                .on_click(move |_, _, cx| resume.update(cx, |store, cx| store.resume(id, cx))),
        )
    } else {
        row.suffix(
            Button::new("move-up")
                .circular()
                .size(ButtonSize::Small)
                .icon("chevron-up")
                .label("Move up")
                .disabled(before.is_none())
                .build(theme)
                .debug_selector(move || "move-up".into())
                .when_some(before, |button, before| {
                    button.on_click(move |_, _, cx| {
                        up.update(cx, |store, cx| store.reorder(id, Some(before), cx))
                    })
                }),
        )
    };
    row.suffix(
        Button::new("remove")
            .circular()
            .size(ButtonSize::Small)
            .icon("close")
            .label("Remove from the queue")
            .build(theme)
            .debug_selector(move || "remove".into())
            .on_click(move |_, _, cx| remove.update(cx, |store, cx| store.cancel(id, cx))),
    )
    .build(theme, cx)
    // Dragged to reorder the queue, the row it's over takes Skaera's drop
    // target look: an accent ring and tint, fading in and out.
    .child(drop_glow::<DraggedJob>(
        format!("queued-{}-drop", id.0),
        10.,
        theme,
    ))
    .on_drag(dragged, |dragged, _, _, cx| {
        cx.new(|_| DragPreview(dragged.title.clone()))
    })
    .on_drop(move |dragged: &DraggedJob, _, cx| {
        dropped.update(cx, |store, cx| {
            let order: Vec<_> = waiting_jobs(store).map(|job| job.id).collect();
            if let Some(before) = drop_before(&order, dragged.id, id) {
                store.reorder(dragged.id, before, cx);
            }
        });
    })
    .into_any_element()
}

/// A finished or failed job: cover, title, how it went and when ("Installed
/// today, 2.1 GB"), and Play; or for a failure, why in a line, Choose drive
/// (an install) and Retry.
fn over_row(
    job: &Job,
    store: &Store,
    handle: &Entity<Store>,
    theme: &Theme,
    cx: &Context<'_, Cubby>,
) -> AnyElement {
    let (title, game) = subject(job, store);
    let id = job.id;
    let retry = handle.clone();
    let failed = matches!(job.state, JobState::Failed { .. });
    let detail = match &job.state {
        JobState::Failed { message } => message.clone(),
        _ => {
            let mut said = done(&job.kind).to_owned();
            if let Some(ended) = job.ended {
                said.push(' ');
                said.push_str(&ago(Some(ended), UnixTime::now()).to_lowercase());
            }
            let size = game
                .and_then(|game| game.install.installation())
                .map(|installation| installation.size)
                .filter(|size| size.0 > 0);
            if let (Some(size), JobKind::Install { .. } | JobKind::Update { .. }) =
                (size, &job.kind)
            {
                said.push_str(&format!(", {size}"));
            }
            said
        }
    };
    let playable = !failed
        && game.is_some_and(|game| matches!(game.install, InstallState::Installed(_)))
        && matches!(
            job.kind,
            JobKind::Install { .. } | JobKind::Update { .. } | JobKind::Verify { .. }
        );
    let game_id = job.kind.game().cloned();
    // A failed install can go elsewhere: drop it (and what it wrote) and
    // ask again where.
    let elsewhere = (failed && matches!(job.kind, JobKind::Install { .. }))
        .then(|| game.cloned())
        .flatten();
    let selector = format!("finished-{}", id.0);
    let mut row = ProgressRow::new(SharedString::from(selector), title)
        .detail(detail)
        .state(if failed {
            // How far it got isn't kept once it's failed: the bar is red,
            // empty, and the detail says why.
            ProgressState::Failed(0.)
        } else {
            ProgressState::Done
        })
        .prefix(thumb(game, 30., theme));
    if let Some(game) = elsewhere {
        let drop_job = handle.clone();
        row = row.suffix(
            Button::new("choose-drive")
                .flat()
                .size(ButtonSize::Small)
                .label("Choose drive")
                .build(theme)
                .debug_selector(|| "choose-drive".into())
                .on_click(cx.listener(move |cubby, _, _, cx| {
                    drop_job.update(cx, |store, cx| store.cancel(id, cx));
                    cubby.open_install(&game, cx);
                })),
        );
    }
    if failed {
        row = row.suffix(
            Button::new("retry")
                .size(ButtonSize::Small)
                .label("Retry")
                .build(theme)
                .on_click(move |_, _, cx| retry.update(cx, |store, cx| store.resume(id, cx))),
        );
    }
    if playable {
        row = row.suffix(
            Button::new("play-finished")
                .size(ButtonSize::Small)
                .label("Play")
                .build(theme)
                .on_click(cx.listener(move |cubby, _, _, cx| {
                    if let Some(game) = game_id.clone() {
                        cubby.launch_game(game, false, cx);
                    }
                })),
        );
    }
    row.build(theme, cx).into_any_element()
}

/// The games with an update waiting to be asked for, each with Update, and
/// Update all at the section's head; none, no section.
fn updates_section(updates: &[Game], handle: &Entity<Store>, theme: &Theme) -> Option<skaera::Div> {
    if updates.is_empty() {
        return None;
    }
    let rows = updates
        .iter()
        .map(|game| {
            let (id, store) = (game.id.clone(), handle.clone());
            let version = game
                .install
                .installation()
                .and_then(|installation| installation.update.clone())
                .filter(|version| !version.is_empty());
            let selector = format!("update-{}", game.id);
            ActionRow::new(game.title.clone())
                .subtitle(match version {
                    Some(version) => format!("Version {version} is ready"),
                    None => "A newer version is ready".to_owned(),
                })
                .prefix(thumb(Some(game), 30., theme))
                .suffix(
                    Button::new(SharedString::from(selector.clone()))
                        .size(ButtonSize::Small)
                        .label("Update")
                        .build(theme)
                        .debug_selector(move || selector)
                        .on_click(move |_, _, cx| {
                            store.update(cx, |store, cx| store.update_game(id.clone(), cx))
                        }),
                )
                .build(theme)
                .into_any_element()
        })
        .collect();
    let all: Vec<_> = updates.iter().map(|game| game.id.clone()).collect();
    let store = handle.clone();
    let update_all = Button::new("update-all")
        .flat()
        .size(ButtonSize::Small)
        .label("Update all")
        .build(theme)
        .debug_selector(|| "update-all".into())
        .on_click(move |_, _, cx| {
            store.update(cx, |store, cx| {
                for id in &all {
                    store.update_game(id.clone(), cx);
                }
            })
        });
    let count = if updates.len() == 1 {
        "1 game".to_owned()
    } else {
        format!("{} games", updates.len())
    };
    Some(section(
        "Updates",
        count,
        Some(update_all.into_any_element()),
        rows,
        theme,
    ))
}

/// A section: its heading (with a muted note, and an action at its end),
/// then its rows in one group, a line between each (Skaera's
/// `PreferencesGroup`).
fn section(
    heading: &'static str,
    note: String,
    action: Option<AnyElement>,
    rows: Vec<AnyElement>,
    theme: &Theme,
) -> skaera::Div {
    PreferencesGroup::new()
        .heading(heading)
        .description(note)
        .when_some(action, |group, action| group.header_suffix(action))
        .rows(rows)
        .build(theme)
        .debug_selector(move || format!("section-{heading}"))
}

/// A progress bar: a track, filled with the accent as far as `fraction`,
/// gliding to each new figure (`id` keeps its place between frames).
pub(super) fn bar(
    id: impl Into<skaera::ElementId>,
    fraction: f32,
    height: f32,
    theme: &Theme,
) -> impl IntoElement {
    skaera::widgets::ProgressBar::new(fraction)
        .height(height)
        .track(theme.selected)
        .fill(theme.accent)
        .glide(id)
        .build(theme)
}

/// What a running job is doing, as a word: "Installing", "Verifying".
fn verb(kind: &JobKind, phase: ProgressPhase) -> &'static str {
    match (phase, kind) {
        (ProgressPhase::Preparing, _) => "Preparing",
        (ProgressPhase::Verifying, _) => "Verifying",
        (_, JobKind::Install { .. }) => "Installing",
        (_, JobKind::Update { .. }) => "Updating",
        (_, JobKind::ChangeAddOns { .. }) => "Changing add-ons",
        (_, JobKind::Verify { .. }) => "Repairing",
        (_, JobKind::Uninstall { .. }) => "Uninstalling",
        (_, JobKind::Move { .. }) => "Moving",
        (_, JobKind::Runner { .. }) => "Downloading",
    }
}

/// What a waiting job will do: "Install", "Update".
fn plan(kind: &JobKind) -> &'static str {
    match kind {
        JobKind::Install { .. } => "Install",
        JobKind::Update { .. } => "Update",
        JobKind::ChangeAddOns { .. } => "Change add-ons",
        JobKind::Verify { .. } => "Check and repair files",
        JobKind::Uninstall { .. } => "Uninstall",
        JobKind::Move { .. } => "Move",
        JobKind::Runner { .. } => "Runner",
    }
}

/// What a finished job did: "Installed", "Updated".
fn done(kind: &JobKind) -> &'static str {
    match kind {
        JobKind::Install { .. } => "Installed",
        JobKind::Update { .. } => "Updated",
        JobKind::ChangeAddOns { .. } => "Add-ons changed",
        JobKind::Verify { .. } => "Files checked and repaired",
        JobKind::Uninstall { .. } => "Uninstalled",
        JobKind::Move { .. } => "Moved",
        JobKind::Runner { .. } => "Downloaded",
    }
}

/// How long `remaining` takes at `per_second`: "6 min", "1 h 20 min",
/// "< 1 min", as short as the rest, or "—" when nothing is moving.
pub(super) fn time_left(remaining: ByteCount, per_second: ByteCount) -> String {
    if per_second.0 == 0 {
        return "—".to_owned();
    }
    let minutes = remaining.0 / per_second.0 / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "< 1 min".to_owned(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_job_lands_where_the_pointer_is() {
        let order = [JobId(1), JobId(2), JobId(3)];
        // Jobs can start or leave while the pointer is down.
        assert_eq!(drop_before(&order, JobId(9), JobId(2)), None);
        assert_eq!(drop_before(&order, JobId(2), JobId(9)), None);
        // Onto itself: it stays.
        assert_eq!(drop_before(&order, JobId(2), JobId(2)), None);
        // Up onto the first: before it.
        assert_eq!(
            drop_before(&order, JobId(3), JobId(1)),
            Some(Some(JobId(1)))
        );
        // Down onto the middle: after it, so before the last.
        assert_eq!(
            drop_before(&order, JobId(1), JobId(2)),
            Some(Some(JobId(3)))
        );
        // Down onto the last: the end of the queue.
        assert_eq!(drop_before(&order, JobId(1), JobId(3)), Some(None));
    }

    #[test]
    fn time_left_reads_naturally() {
        let mb = 1_000_000;
        assert_eq!(time_left(ByteCount(0), ByteCount(0)), "—");
        assert_eq!(time_left(ByteCount(30 * mb), ByteCount(mb)), "< 1 min");
        assert_eq!(time_left(ByteCount(360 * mb), ByteCount(mb)), "6 min");
        assert_eq!(time_left(ByteCount(3600 * mb), ByteCount(mb)), "1 h");
        assert_eq!(time_left(ByteCount(4800 * mb), ByteCount(mb)), "1 h 20 min");
    }
}
