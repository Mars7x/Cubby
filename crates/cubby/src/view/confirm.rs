//! A question before something that can't be taken back: what it does, a
//! tick box for something more it can do, Cancel, and the button that does
//! it (the shared `AlertDialog`). Cancel, Escape, or a press outside closes
//! it, doing nothing. Enter confirms, unless the action can't be taken back:
//! then the keyboard starts on Cancel.

use super::root::Cubby;
use crate::theme::Theme;
use cubby_proto::Chat;
use skaera::prelude::*;
use skaera::widgets::{AlertDialog, ResponseAppearance};
use skaera::{AnyElement, Context, SharedString};

/// What confirming does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ConfirmAction {
    /// Leave a group chat.
    LeaveChat(Chat),
    /// Remove an established friendship.
    Unfriend(cubby_proto::Person),
    /// Block someone.
    Block(cubby_proto::Person),
    /// Sign out of a service (option CA).
    SignOut(cubby_core::Source),
    /// Uninstall a game; its data too if the tick box is ticked (option UA).
    Uninstall(cubby_core::GameId),
    /// Start a game again (option SA).
    Launch(cubby_core::GameId),
    /// Start a game though its cloud saves can't be brought down (SA).
    LaunchWithoutSaves(cubby_core::GameId),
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

impl Cubby {
    pub(super) fn ask(&mut self, confirming: Confirming, cx: &mut Context<'_, Cubby>) {
        self.confirming = Some(confirming);
        cx.notify();
    }

    pub(super) fn close_confirm(&mut self, cx: &mut Context<'_, Cubby>) {
        self.confirming = None;
        cx.notify();
    }

    pub(super) fn confirm(&mut self, cx: &mut Context<'_, Cubby>) {
        let Some(confirming) = self.confirming.take() else {
            return;
        };
        let ticked = confirming.choice.as_ref().is_some_and(|choice| choice.on);
        self.carry_out(confirming.action, ticked, cx);
    }

    /// The question's second button: its own action.
    pub(super) fn confirm_second(&mut self, cx: &mut Context<'_, Cubby>) {
        let Some((_, action)) = self
            .confirming
            .take()
            .and_then(|confirming| confirming.second)
        else {
            return;
        };
        self.carry_out(action, false, cx);
    }

    fn carry_out(&mut self, action: ConfirmAction, ticked: bool, cx: &mut Context<'_, Cubby>) {
        match action {
            ConfirmAction::Launch(game) => self.launch_game(game, false, cx),
            ConfirmAction::LaunchWithoutSaves(game) => self.launch_game(game, true, cx),
            ConfirmAction::Unfriend(person) => {
                self.store.update(cx, |store, cx| {
                    store.send(cubby_proto::Request::Unfriend(person), cx)
                });
                self.close_profile(cx);
            }
            ConfirmAction::Block(person) => {
                self.store.update(cx, |store, cx| {
                    store.send(
                        cubby_proto::Request::SetBlocked {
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
                    store.send(cubby_proto::Request::Uninstall { game, with_data }, cx)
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
        cx.notify();
    }
}

impl ConfirmAction {
    /// Whether it can't be taken back: its button is red.
    fn destructive(&self) -> bool {
        matches!(
            self,
            ConfirmAction::Uninstall(_) | ConfirmAction::LeaveChat(_) | ConfirmAction::Unfriend(_)
        )
    }
}

pub(super) fn dialog(
    confirming: &Confirming,
    phase: super::motion::Phase,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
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
        .palette(theme)
        .phase(phase)
        .response("confirm-cancel", "Cancel", ResponseAppearance::Default)
        .close_response("confirm-cancel");
    if let Some((label, _)) = &confirming.second {
        alert = alert.response("confirm-second", *label, ResponseAppearance::Default);
    }
    if let Some(choice) = &confirming.choice {
        let cubby = cx.entity().downgrade();
        alert = alert
            .choice(skaera::widgets::dialog::Choice {
                label: choice.label.clone(),
                detail: Some(choice.detail.clone()),
                on: choice.on,
            })
            .on_choice(move |on, _, cx| {
                let on = *on;
                let _ = cubby.update(cx, |cubby, cx| {
                    if let Some(choice) = cubby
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
        .on_response(move |id, _, cx| {
            let _ = answer.update(cx, |cubby, cx| match id.as_ref() {
                "confirm-action" => cubby.confirm(cx),
                "confirm-second" => cubby.confirm_second(cx),
                _ => cubby.close_confirm(cx),
            });
        })
        .on_close(move |_, cx| {
            let _ = close.update(cx, |cubby, cx| cubby.close_confirm(cx));
        })
        .into_any_element()
}
