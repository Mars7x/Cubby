//! A small dialog with one field, frosted over a game's page as the
//! install dialog is: a beta code (option DH, from the Version menu's
//! "Enter a beta code…"; the branches it opens join the menu, and a code
//! that opens none says so in a notice), or a nickname for someone (from
//! their profile; left empty, it takes theirs away), on the shared
//! `Dialog`, a form with Cancel and its button in its header. Its button
//! (or Enter) gives what's typed; Cancel, Escape, or a click outside closes
//! it.

use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{Dialog, Entry, ResponseAppearance};
use skaera::{AnyElement, Context, Focusable, Window};
use skiff_core::GameId;
use skiff_proto::Person;

/// What the dialog asks for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PromptFor {
    /// A beta code for a game.
    BetaCode(GameId),
    /// A nickname for someone.
    Nickname(Person),
}

impl Skiff {
    pub(super) fn open_beta_code(
        &mut self,
        game: GameId,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        self.open_prompt(PromptFor::BetaCode(game), "Beta code", window, cx);
    }

    /// Asks for a nickname for `person`.
    pub(super) fn open_nickname(
        &mut self,
        person: Person,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        self.open_prompt(PromptFor::Nickname(person), "Nickname", window, cx);
    }

    fn open_prompt(
        &mut self,
        prompt: PromptFor,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        self.beta_code_input.update(cx, |input, cx| {
            input.set_text("", cx);
            input.set_placeholder(placeholder, cx);
        });
        let handle = self.beta_code_input.read(cx).focus_handle(cx);
        window.focus(&handle);
        self.beta_code = Some(prompt);
        cx.notify();
    }

    pub(super) fn close_beta_code(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        self.beta_code = None;
        self.refocus(window);
        cx.notify();
    }

    pub(super) fn confirm_beta_code(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        let text = self.beta_code_input.read(cx).text().trim().to_owned();
        match self.beta_code.clone() {
            Some(PromptFor::BetaCode(game)) => {
                if text.is_empty() {
                    return;
                }
                self.store
                    .update(cx, |store, cx| store.unlock_branches(game, text, cx));
            }
            // Empty takes the nickname away.
            Some(PromptFor::Nickname(person)) => {
                self.store.update(cx, |store, cx| {
                    store.send(
                        skiff_proto::Request::SetNickname {
                            person,
                            nickname: text,
                        },
                        cx,
                    )
                });
            }
            None => {}
        }
        self.beta_code = None;
        self.refocus(window);
        cx.notify();
    }
}

pub(super) fn dialog(
    skiff: &Skiff,
    prompt: &PromptFor,
    phase: super::motion::Phase,
    over_art: bool,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    // Over a game's page, which blurs its art, glass (Skaera's surface rule);
    // its field in the glass palette.
    let palette = super::dialog_palette(theme, over_art);
    let theme = &skaera::widgets::dialog::content_palette(&palette);
    let (title, body, label) = match prompt {
        PromptFor::Nickname(_) => (
            "Give them a nickname",
            "Only you see it, in place of their name. Leave it empty to use theirs.",
            "Save",
        ),
        _ => (
            "Enter a beta code",
            "The game's developer gives it out for a private beta.",
            "Unlock",
        ),
    };
    let field = Entry::new("beta-code-field", skiff.beta_code_input.clone()).build(theme, cx);
    let (answer, close) = (cx.entity().downgrade(), cx.entity().downgrade());
    // A form, as libadwaita's: Cancel and the action in its header. Enter and
    // Escape in the field are the field's own (`Submitted` and `Cancelled`).
    Dialog::new("beta-code")
        .title(title)
        .description(body)
        .cancel("Cancel")
        .action("confirm-beta-code", label, ResponseAppearance::Suggested)
        .on_action(move |window, cx| {
            let _ = answer.update(cx, |skiff, cx| skiff.confirm_beta_code(window, cx));
        })
        .on_close(move |window, cx| {
            let _ = close.update(cx, |skiff, cx| skiff.close_beta_code(window, cx));
        })
        .palette(&palette)
        .phase(phase)
        .child(skaera::widgets::dialog::body(body, theme))
        .child(field)
        .into_any_element()
}
