//! Signing in to a service that signs in in the window (Steam; option CL,
//! from mockups): one dialog with the account's name and password beside
//! a QR code for the service's phone app, as Steam's own sign-in has them.
//! Either works; the QR code is asked for as the dialog opens, and a
//! password sent replaces it.
//!
//! After the password the service may ask for a code (from its app, or an
//! email) or for approval in its app; the dialog turns to that. A five-letter
//! code sends itself. The daemon does the signing in and keeps the tokens;
//! the window only shows how it goes (`Event::SignIn`), and keeps the
//! password no longer than it takes to send.

use super::parts::icon;
use super::root::Skiff;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{Button, Dialog, Entry, LinkButton, PasswordEntry};
use skaera::widgets::{TextInput, TextInputEvent};
use skaera::{
    AnyElement, Bounds, Context, Entity, Focusable, FontWeight, SharedString, Subscription, Window,
    canvas, div, fill, point, px,
};
use skiff_core::Source;
use skiff_proto::{Request, SignInStep, SignInWith};

/// Steam Guard's codes are this long.
const CODE_LENGTH: usize = 5;

/// The dialog's state while it's open. Cloned to draw it while it fades out
/// after closing.
#[derive(Clone)]
pub(crate) struct PasswordSignIn {
    pub(crate) source: Source,
    name: Entity<TextInput>,
    password: Entity<TextInput>,
    code: Entity<TextInput>,
    /// The QR code, once the service gave its address.
    qr: Option<Qr>,
    step: Step,
    /// Waiting for the service.
    busy: bool,
    error: Option<SharedString>,
    /// Shared with the copy drawn while the dialog fades out.
    _events: std::rc::Rc<Vec<Subscription>>,
}

/// Which part of signing in the dialog shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Name and password, beside the QR code.
    Form,
    /// A code, sent to `email` (hinted) or from the service's app.
    Code { email: Option<String> },
    /// Approval in the service's app; `or_code`: a code from it works too.
    Approval { or_code: bool },
}

/// A QR code's squares, row by row.
#[derive(Debug, Clone)]
struct Qr {
    width: usize,
    dark: Vec<bool>,
}

impl Qr {
    fn of(text: &str) -> Option<Qr> {
        let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
        Some(Qr {
            width: code.width(),
            dark: code
                .to_colors()
                .into_iter()
                .map(|colour| colour == qrcode::Color::Dark)
                .collect(),
        })
    }
}

impl Skiff {
    /// Opens the dialog for `source`, and asks it for a QR code.
    pub(super) fn open_password_sign_in(
        &mut self,
        source: Source,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        // Each is named by its entry's label above it, so has no placeholder.
        let name = cx.new(|cx| TextInput::new("", "", cx));
        let password = cx.new(|cx| TextInput::new("", "", cx).secret());
        let code = cx.new(|cx| TextInput::new("", "", cx));
        let events = vec![
            cx.subscribe_in(&name, window, |skiff, _, event, window, cx| match event {
                TextInputEvent::Submitted => {
                    if let Some(dialog) = &skiff.password_sign_in {
                        window.focus(&dialog.password.read(cx).focus_handle(cx));
                    }
                }
                TextInputEvent::Cancelled => skiff.close_password_sign_in(cx),
                TextInputEvent::Changed => cx.notify(),
            }),
            cx.subscribe_in(&password, window, |skiff, _, event, _, cx| match event {
                TextInputEvent::Submitted => skiff.send_password(cx),
                TextInputEvent::Cancelled => skiff.close_password_sign_in(cx),
                TextInputEvent::Changed => cx.notify(),
            }),
            cx.subscribe_in(&code, window, |skiff, input, event, _, cx| match event {
                TextInputEvent::Submitted => skiff.send_sign_in_code(cx),
                TextInputEvent::Cancelled => skiff.close_password_sign_in(cx),
                TextInputEvent::Changed => {
                    let typed = input.read(cx).text().trim().len();
                    if typed == CODE_LENGTH {
                        skiff.send_sign_in_code(cx);
                    }
                    cx.notify();
                }
            }),
        ];
        window.focus(&name.read(cx).focus_handle(cx));
        self.password_sign_in = Some(PasswordSignIn {
            source,
            name,
            password,
            code,
            qr: None,
            step: Step::Form,
            busy: false,
            error: None,
            _events: std::rc::Rc::new(events),
        });
        self.ask_for_qr(source, cx);
        cx.notify();
    }

    /// Asks the service to begin a QR sign-in; its code comes as an event.
    fn ask_for_qr(&mut self, source: Source, cx: &mut Context<'_, Skiff>) {
        let reply = self.store.update(cx, |store, cx| {
            store.request(
                Request::BeginSignIn {
                    source,
                    with: SignInWith::Qr,
                },
                cx,
            )
        });
        cx.spawn(async move |this, cx| {
            if let Err(err) = reply.await {
                let _ = this.update(cx, |skiff, cx| {
                    if let Some(dialog) = skiff.password_sign_in.as_mut() {
                        dialog.error = Some(err.to_string().into());
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Sends the name and password. A wrong one is said at once, and the
    /// QR code comes back.
    fn send_password(&mut self, cx: &mut Context<'_, Skiff>) {
        let Some(dialog) = self.password_sign_in.as_mut() else {
            return;
        };
        let name = dialog.name.read(cx).text().trim().to_owned();
        let password = dialog.password.read(cx).text().to_owned();
        if name.is_empty() || password.is_empty() || dialog.busy {
            return;
        }
        dialog.busy = true;
        dialog.error = None;
        // Sent: the field forgets it.
        dialog
            .password
            .update(cx, |input, cx| input.set_text("", cx));
        let source = dialog.source;
        let reply = self.store.update(cx, |store, cx| {
            store.request(
                Request::BeginSignIn {
                    source,
                    with: SignInWith::Password { name, password },
                },
                cx,
            )
        });
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |skiff, cx| {
                let Some(dialog) = skiff.password_sign_in.as_mut() else {
                    return;
                };
                dialog.busy = false;
                match reply {
                    // What the service asks next comes as an event; the QR
                    // code is over.
                    Ok(_) => dialog.qr = None,
                    Err(err) => {
                        dialog.error = Some(err.to_string().into());
                        skiff.ask_for_qr(source, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn send_sign_in_code(&mut self, cx: &mut Context<'_, Skiff>) {
        let Some(dialog) = self.password_sign_in.as_mut() else {
            return;
        };
        let code = dialog.code.read(cx).text().trim().to_owned();
        if code.is_empty() || dialog.busy {
            return;
        }
        dialog.busy = true;
        dialog.error = None;
        let source = dialog.source;
        let reply = self.store.update(cx, |store, cx| {
            store.request(Request::SignInCode { source, code }, cx)
        });
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |skiff, cx| {
                if let Some(dialog) = skiff.password_sign_in.as_mut() {
                    dialog.busy = false;
                    if let Err(err) = reply {
                        dialog.error = Some(err.to_string().into());
                        dialog.code.update(cx, |input, cx| input.set_text("", cx));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// How a sign-in is going, from the daemon.
    pub(super) fn sign_in_step(
        &mut self,
        source: Source,
        step: &SignInStep,
        window: &mut Window,
        cx: &mut Context<'_, Skiff>,
    ) {
        let Some(dialog) = self
            .password_sign_in
            .as_mut()
            .filter(|dialog| dialog.source == source)
        else {
            return;
        };
        match step {
            SignInStep::Qr(url) => {
                if dialog.step == Step::Form && !dialog.busy {
                    dialog.qr = Qr::of(url);
                }
            }
            SignInStep::NeedsCode { email } => {
                dialog.step = Step::Code {
                    email: email.clone(),
                };
                dialog.error = None;
                window.focus(&dialog.code.read(cx).focus_handle(cx));
            }
            SignInStep::NeedsApproval { or_code } => {
                dialog.step = Step::Approval { or_code: *or_code };
                dialog.error = None;
                if *or_code {
                    window.focus(&self.stops.get("use-a-code", cx));
                }
            }
            SignInStep::WrongCode => {
                dialog.error = Some("That code is wrong, or has expired".into());
            }
            SignInStep::Failed(why) => {
                // The password was forgotten as it was sent.
                window.focus(&dialog.password.read(cx).focus_handle(cx));
                dialog.step = Step::Form;
                dialog.busy = false;
                dialog.error = Some(why.clone().into());
                dialog.qr = None;
                self.ask_for_qr(source, cx);
            }
            SignInStep::Done => {
                self.password_sign_in = None;
            }
        }
        cx.notify();
    }

    /// Asks for a code instead of approval in the app.
    fn use_a_code(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        if let Some(dialog) = self.password_sign_in.as_mut() {
            dialog.step = Step::Code { email: None };
            window.focus(&dialog.code.read(cx).focus_handle(cx));
            cx.notify();
        }
    }

    /// Closes the dialog and gives up the sign-in.
    pub(super) fn close_password_sign_in(&mut self, cx: &mut Context<'_, Skiff>) {
        if let Some(dialog) = self.password_sign_in.take() {
            let source = dialog.source;
            self.store.update(cx, |store, cx| {
                store.send(Request::CancelSignIn(source), cx)
            });
        }
        cx.notify();
    }

    /// The step the dialog shows, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn password_sign_in_shows(&self) -> Option<&'static str> {
        self.password_sign_in
            .as_ref()
            .map(|dialog| match dialog.step {
                Step::Form => "form",
                Step::Code { .. } => "code",
                Step::Approval { .. } => "approval",
            })
    }
}

/// The dialog over a dimmed window.
pub(super) fn dialog(
    skiff: &Skiff,
    dialog: &PasswordSignIn,
    phase: super::motion::Phase,
    name: &str,
    over_art: bool,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    // Over a game's page, which blurs its art, glass (Skaera's surface
    // rule); what's in it in the glass palette.
    let palette = super::dialog_palette(theme, over_art);
    let theme = &skaera::widgets::dialog::content_palette(&palette);
    let title = match dialog.step {
        Step::Form => format!("Sign in to {name}"),
        Step::Code { .. } => "Enter the code".to_owned(),
        Step::Approval { .. } => "Approve on your phone".to_owned(),
    };
    let body = match &dialog.step {
        Step::Form => form(dialog, name, theme, cx),
        Step::Code { email } => code_step(dialog, email.as_deref(), name, theme, cx),
        Step::Approval { or_code } => approval_step(skiff, *or_code, name, theme, cx),
    };
    let error = dialog.error.clone().map(|error| {
        super::parts::spoken_error("password-sign-in-error", &error)
            .text_size(skaera::widgets::text::SECONDARY.px())
            .font_weight(FontWeight::NORMAL)
            .text_color(theme.error)
            .child(error)
    });
    let close = cx.entity().downgrade();
    // Its title and × in its header, as libadwaita's dialogs have them.
    Dialog::new("password-sign-in")
        .title(title)
        .close_button(true)
        .palette(&palette)
        .phase(phase)
        .on_close(move |_, cx| {
            let _ = close.update(cx, |skiff, cx| skiff.close_password_sign_in(cx));
        })
        .content_width(if dialog.step == Step::Form {
            560.
        } else {
            400.
        })
        .child(body)
        .children(error)
        .into_any_element()
}

/// Name and password on the left, the QR code on the right.
fn form(
    dialog: &PasswordSignIn,
    name: &str,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let label = if dialog.busy {
        "Signing in…"
    } else {
        "Sign in"
    };
    let left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            Entry::new("sign-in-name", dialog.name.clone())
                .label("Account name")
                .build(theme, cx),
        )
        .child(
            PasswordEntry::new("sign-in-password", dialog.password.clone())
                .label("Password")
                .palette(theme),
        )
        .child(
            div().mt(px(6.)).flex().child(
                Button::new("send-password")
                    .primary()
                    .label(label)
                    .build(theme)
                    .debug_selector(|| "send-password".into())
                    .on_click(cx.listener(|skiff, _, _, cx| skiff.send_password(cx))),
            ),
        );
    let qr = match &dialog.qr {
        Some(qr) => qr_code(qr.clone(), 160.).into_any_element(),
        // nothing-custom: qr-code, its place while the service sends it.
        None => div()
            .size(px(160.))
            .rounded(px(14.))
            .bg(theme.fill)
            .into_any_element(),
    };
    let right = div()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(qr)
        .child(
            div()
                .w(px(160.))
                .text_center()
                .text_size(skaera::widgets::text::SECONDARY.px())
                .font_weight(FontWeight::NORMAL)
                .text_color(theme.muted)
                .child(format!("Or scan with the {name} app")),
        );
    div()
        .flex()
        .gap(px(24.))
        .child(left)
        .child(div().w(px(1.)).bg(theme.rule))
        .child(right)
        .into_any_element()
}

/// A QR code, white with a quiet margin as scanners want it, its squares
/// painted as quads.
fn qr_code(qr: Qr, side: f32) -> impl IntoElement {
    // nothing-custom: qr-code, the service's code painted module by module.
    div()
        .size(px(side))
        .rounded(px(14.))
        .bg(skaera::white())
        .p(px(10.))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<skaera::Pixels>, _, window, _| {
                    let width = qr.width.max(1);
                    let module = bounds.size.width / width as f32;
                    for (index, dark) in qr.dark.iter().enumerate() {
                        if !dark {
                            continue;
                        }
                        let (row, column) = (index / width, index % width);
                        let origin = point(
                            bounds.left() + module * column as f32,
                            bounds.top() + module * row as f32,
                        );
                        window.paint_quad(fill(
                            Bounds::new(origin, skaera::size(module + px(0.5), module + px(0.5))),
                            skaera::black(),
                        ));
                    }
                },
            )
            .size_full(),
        )
}

fn code_step(
    dialog: &PasswordSignIn,
    email: Option<&str>,
    name: &str,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let from = match email {
        Some(email) if !email.is_empty() => format!("{name} sent a code to {email}"),
        Some(_) => format!("{name} sent a code by email"),
        None => format!("From Steam Guard in the {name} app on your phone"),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(from),
        )
        .child(
            Entry::new("sign-in-code", dialog.code.clone())
                .label("Code")
                .build(theme, cx),
        )
        .when(dialog.busy, |step| {
            step.child(
                super::parts::spoken("sign-in-checking", "Checking…")
                    .text_size(skaera::widgets::text::SECONDARY.px())
                    .text_color(theme.muted)
                    .child("Checking…"),
            )
        })
        .into_any_element()
}

fn approval_step(
    skiff: &Skiff,
    or_code: bool,
    name: &str,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.))
        .child(icon("phone", 36., theme.accent))
        .child(
            div()
                .text_center()
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(format!(
                    "{name} sent a sign-in request to its app on your phone. Approve it there"
                )),
        )
        .when(or_code, |step| {
            step.child(
                LinkButton::new("use-a-code", "", "Enter a code instead")
                    .external(false)
                    .on_click(cx.listener(|skiff, _, window, cx| skiff.use_a_code(window, cx)))
                    .build(theme, cx)
                    .track_focus(&skiff.stops.get("use-a-code", cx)),
            )
        })
        .into_any_element()
}
