//! A question before something that can't be taken back: what it does, a
//! tick box for something more it can do, Cancel, and the button that does
//! it (the shared `AlertDialog`). Cancel, Escape, or a press outside closes
//! it, doing nothing. Enter confirms, unless the action can't be taken back:
//! then the keyboard starts on Cancel.

use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{AlertDialog, ResponseAppearance};
use skaera::{AnyElement, Context, SharedString, Window};
use skiff_proto::Chat;

/// What confirming does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ConfirmAction {
    /// Leave a group chat.
    LeaveChat(Chat),
    /// Block someone.
    Block(skiff_proto::Person),
    /// Sign out of a service (option CA).
    SignOut(skiff_core::Source),
    /// Uninstall a game; its data too if the tick box is ticked (option UA).
    Uninstall(skiff_core::GameId),
    /// Start a game again (option SA).
    Launch(skiff_core::GameId),
    /// Start a game though its cloud saves can't be brought down (SA).
    LaunchWithoutSaves(skiff_core::GameId),
}

/// Something more confirming can do, ticked or not: off at first.
#[derive(Clone)]
pub(crate) struct Choice {
    pub(crate) label: SharedString,
    pub(crate) detail: SharedString,
    pub(crate) on: bool,
}

/// The open question (cloned to draw it while it fades out after
/// closing).
#[derive(Clone)]
pub(crate) struct Confirming {
    pub(crate) title: SharedString,
    pub(crate) body: SharedString,
    pub(crate) label: &'static str,
    pub(crate) action: ConfirmAction,
    pub(crate) choice: Option<Choice>,
    /// Another way on, beside the main button: its label and what it does.
    pub(crate) second: Option<(&'static str, ConfirmAction)>,
}

impl Skiff {
    pub(super) fn ask(
        &mut self,
        confirming: Confirming,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        // Out of any field: the dialog takes the keyboard as it opens, for
        // Enter and Escape.
        self.refocus(window);
        self.confirming = Some(confirming);
        cx.notify();
    }

    pub(super) fn close_confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        self.confirming = None;
        self.refocus(window);
        cx.notify();
    }

    pub(super) fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        let Some(confirming) = self.confirming.take() else {
            return;
        };
        let ticked = confirming.choice.as_ref().is_some_and(|choice| choice.on);
        self.carry_out(confirming.action, ticked, window, cx);
    }

    /// The question's second button: its own action.
    pub(super) fn confirm_second(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        let Some((_, action)) = self
            .confirming
            .take()
            .and_then(|confirming| confirming.second)
        else {
            return;
        };
        self.carry_out(action, false, window, cx);
    }

    fn carry_out(
        &mut self,
        action: ConfirmAction,
        ticked: bool,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        match action {
            ConfirmAction::Launch(game) => self.launch_game(game, false, cx),
            ConfirmAction::LaunchWithoutSaves(game) => self.launch_game(game, true, cx),
            ConfirmAction::Block(person) => {
                self.store.update(cx, |store, cx| {
                    store.send(
                        skiff_proto::Request::SetBlocked {
                            person,
                            block: true,
                        },
                        cx,
                    )
                });
                self.close_profile(cx);
            }
            ConfirmAction::Uninstall(game) => {
                let with_data = ticked;
                self.store.update(cx, |store, cx| {
                    store.send(skiff_proto::Request::Uninstall { game, with_data }, cx)
                });
            }
            ConfirmAction::SignOut(source) => {
                self.store
                    .update(cx, |store, cx| store.sign_out(source, cx));
            }
            ConfirmAction::LeaveChat(chat) => {
                if self.chat.as_ref() == Some(&chat) {
                    self.chat = None;
                    self.sync_chat(cx);
                }
                self.store
                    .update(cx, |store, cx| store.leave_chat(chat, cx));
            }
        }
        self.refocus(window);
        cx.notify();
    }
}

impl ConfirmAction {
    /// Whether it can't be taken back: its button is red.
    fn destructive(&self) -> bool {
        matches!(
            self,
            ConfirmAction::Uninstall(_) | ConfirmAction::LeaveChat(_)
        )
    }
}

pub(super) fn dialog(
    confirming: &Confirming,
    phase: super::motion::Phase,
    over_art: bool,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    // Red where it can't be taken back: the alert then opens with the
    // keyboard on Cancel, so Enter never does it by accident.
    let action = if confirming.action.destructive() {
        ResponseAppearance::Destructive
    } else {
        ResponseAppearance::Suggested
    };
    let mut alert = AlertDialog::new("confirm", confirming.title.clone())
        .body(confirming.body.clone())
        // Over a game's page, which blurs its art, glass; elsewhere the
        // page's own dark colour (Skaera's surface rule).
        .palette(&super::dialog_palette(theme, over_art))
        .phase(phase)
        .response("confirm-cancel", "Cancel", ResponseAppearance::Default)
        .close_response("confirm-cancel");
    if let Some((label, _)) = &confirming.second {
        alert = alert.response("confirm-second", *label, ResponseAppearance::Default);
    }
    if let Some(choice) = &confirming.choice {
        let skiff = cx.entity().downgrade();
        alert = alert
            .choice(skaera::widgets::dialog::Choice {
                label: choice.label.clone(),
                detail: Some(choice.detail.clone()),
                on: choice.on,
            })
            .on_choice(move |on, _, cx| {
                let on = *on;
                let _ = skiff.update(cx, |skiff, cx| {
                    if let Some(choice) = skiff
                        .confirming
                        .as_mut()
                        .and_then(|confirming| confirming.choice.as_mut())
                    {
                        choice.on = on;
                        cx.notify();
                    }
                });
            });
    }
    let (answer, close) = (cx.entity().downgrade(), cx.entity().downgrade());
    alert
        .response("confirm-action", confirming.label, action)
        .default_response("confirm-action")
        .on_response(move |id, window, cx| {
            let _ = answer.update(cx, |skiff, cx| match id.as_ref() {
                "confirm-action" => skiff.confirm(window, cx),
                "confirm-second" => skiff.confirm_second(window, cx),
                _ => skiff.close_confirm(window, cx),
            });
        })
        .on_close(move |window, cx| {
            let _ = close.update(cx, |skiff, cx| skiff.close_confirm(window, cx));
        })
        .into_any_element()
}
