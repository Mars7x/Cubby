//! The small window a game's launcher in the app grid opens (`skiff play`,
//! decision 0025): the game, the step it's on with how far, and Cancel
//! (option A, from mockups). It closes once the game itself is running, or
//! if it can't start says why, with a way into Skiff.

use crate::store::{Status, Store};
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::Spinner;
use skaera::widgets::{Button, ButtonSize, ProgressBar};
use skaera::{App, Context, Entity, ObjectFit, Window, div, img, px};
use skiff_core::GameId;
use skiff_proto::Request;

/// The window's size, in points.
pub(crate) const WIDTH: f32 = 380.;
pub(crate) const HEIGHT: f32 = 160.;
/// Its corners' radius, in points.
const RADIUS: f32 = 14.;

/// A game being started from its launcher.
pub(crate) struct LaunchWindow {
    store: Entity<Store>,
    game: GameId,
    /// The start has been asked for.
    asked: bool,
    /// Why it couldn't start.
    failed: Option<String>,
    /// The window's own keyboard focus, and the ring round what has it.
    focus: skaera::FocusHandle,
    ring: skaera::widgets::focus::Ring,
}

impl LaunchWindow {
    pub(crate) fn new(
        store: Entity<Store>,
        game: GameId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        cx.observe(&store, |this, _, cx| this.update(cx)).detach();
        // The desktop's colour scheme as it changes.
        cx.observe_window_appearance(window, |_, window, cx| {
            Theme::follow_window(window, cx);
            cx.notify();
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus);
        LaunchWindow {
            store,
            game,
            asked: false,
            failed: None,
            focus,
            ring: Default::default(),
        }
    }

    /// Asks for the start once the service is there; closes once the game
    /// runs.
    fn update(&mut self, cx: &mut Context<'_, Self>) {
        let store = self.store.read(cx);
        if store.playing_since(&self.game).is_some() {
            cx.quit();
            return;
        }
        if self.asked || !matches!(store.status(), Status::Ready) {
            cx.notify();
            return;
        }
        self.asked = true;
        let reply = self.store.update(cx, |store, cx| {
            store.request(Request::Launch(self.game.clone()), cx)
        });
        cx.spawn(async move |this, cx| {
            if let Err(err) = reply.await {
                let _ = this.update(cx, |this, cx| {
                    this.failed = Some(err.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Closes: as Cancel while it starts, as Close once it couldn't.
    fn close(&mut self, cx: &mut Context<'_, Self>) {
        if self.failed.is_some() {
            cx.quit();
        } else {
            self.cancel(cx);
        }
    }

    /// Stops the start and closes.
    fn cancel(&mut self, cx: &mut Context<'_, Self>) {
        let game = self.game.clone();
        self.store.update(cx, |store, cx| store.stop(game, cx));
        cx.quit();
    }

    /// Opens Skiff on the game's page, where Play says more, and closes.
    fn open_skiff(&mut self, cx: &mut Context<'_, Self>) {
        if let Ok(program) = std::env::current_exe() {
            let _ = std::process::Command::new(program)
                .arg(self.game.to_string())
                .spawn();
        }
        cx.quit();
    }
}

impl Render for LaunchWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // Frosted glass, as menus and dialogs are: the palette made for it,
        // washes of white that let the blur show through.
        let theme = cx.global::<Theme>().on_glass();
        let store = self.store.read(cx);
        let game = store.game(&self.game).cloned();
        let title = game
            .as_ref()
            .map_or_else(|| self.game.to_string(), |game| game.title.clone());
        let progress = store
            .starting(&self.game)
            .map(|starting| &starting.progress);
        // The step under way, with how far where it can tell, and the whole
        // start's share done, each step an equal part.
        let (step, doing, share) = match (&self.failed, progress) {
            (Some(why), _) => ("", why.clone(), None),
            (None, Some(progress)) => {
                let steps = progress.plan.len() + 1;
                let step = progress
                    .plan
                    .get(progress.done)
                    .map_or("Starting the game", |step| {
                        super::game::start_step_words(*step).0
                    });
                let doing = match progress.percent {
                    Some(percent) => format!("{step}, {percent}%"),
                    None => step.to_owned(),
                };
                let within = f32::from(progress.percent.unwrap_or(0)) / 100.;
                let share = (progress.done as f32 + within) / steps as f32;
                (step, doing, Some((share, progress.done + 1, steps)))
            }
            (None, None) => ("Getting ready", "Getting ready".to_owned(), None),
        };
        let picture = game
            .as_ref()
            .and_then(|game| game.art.cover.clone().or_else(|| game.art.icon.clone()));
        let failed = self.failed.is_some();
        // The step alone, not each percent, is read out; why it failed, at
        // once.
        let spoken = match &self.failed {
            Some(why) => super::parts::spoken_error("launch-step", &why.clone().into()),
            None => super::parts::spoken("launch-step", step),
        };
        self.ring.begin();
        self.ring.follow_focus(true);

        div()
            // Its keys: Escape, and what closes Skiff's window.
            .key_context("Skiff")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &super::root::CloseWindow, _, cx| this.close(cx)))
            .on_key_down(cx.listener(|this, event: &skaera::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    this.close(cx);
                }
            }))
            .relative()
            .size_full()
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(14.))
            // Glass, as every frosted panel is; the window is see-through
            // (`main.rs`), so the desktop shows blurred behind it.
            .rounded(px(RADIUS))
            .map(|card| card.glass(theme.main))
            .font_family(theme.font.clone())
            .text_color(theme.text)
            // The game's row moves the window, which has no title bar, and
            // answers a double and a right click as one would.
            .child(
                div()
                    .id("launch-header")
                    .relative()
                    .child(skaera::widgets::window::drag_area("launch-header-drag"))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        // nothing-custom: game-art, its cover (or icon) as a
                        // small card.
                        div()
                            .size(px(48.))
                            .flex_none()
                            .rounded(px(11.))
                            .overflow_hidden()
                            .bg(theme.fill)
                            .children(
                                picture
                                    .map(|path| img(path).size_full().object_fit(ObjectFit::Cover)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(skaera::widgets::text::BODY.px())
                                    .font_weight(skaera::FontWeight::MEDIUM)
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                spoken
                                    .debug_selector(|| "launch-step".into())
                                    .text_size(skaera::widgets::text::SECONDARY.px())
                                    .text_color(if failed { theme.error } else { theme.muted })
                                    .child(doing),
                            ),
                    ),
            )
            .child(
                ProgressBar::new(share.map_or(0., |(share, ..)| share).clamp(0., 1.))
                    .height(4.)
                    .fill(if failed { theme.error } else { theme.accent })
                    .build(&theme),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(skaera::widgets::text::CAPTION.px())
                            .text_color(theme.muted)
                            .when(!failed && share.is_none(), |row| {
                                row.child(Spinner::new("launch-waiting", 12., theme.muted))
                            })
                            .children(
                                share.map(|(_, step, steps)| format!("Step {step} of {steps}")),
                            ),
                    )
                    .child(if failed {
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                Button::new("launch-open")
                                    .size(ButtonSize::Small)
                                    .label("Open Skiff")
                                    .build(&theme)
                                    .on_click(cx.listener(|this, _, _, cx| this.open_skiff(cx))),
                            )
                            .child(
                                Button::new("launch-close")
                                    .size(ButtonSize::Small)
                                    .label("Close")
                                    .build(&theme)
                                    .on_click(|_, _, cx: &mut App| cx.quit()),
                            )
                            .into_any_element()
                    } else {
                        Button::new("launch-cancel")
                            .size(ButtonSize::Small)
                            .label("Cancel")
                            .build(&theme)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                            .into_any_element()
                    }),
            )
            .child(
                self.ring
                    .overlay(window.focus_visible(), skaera::widgets::motion::animate(cx)),
            )
    }
}
