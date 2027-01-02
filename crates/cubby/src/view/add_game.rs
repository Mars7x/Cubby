//! Adding a game of your own (options CH–CK, from mockups): one small
//! dialog in steps.
//!
//! - **Choose:** Flatpak or Program.
//! - **Flatpak:** the installed Flatpaks that file themselves under Game;
//!   each + adds it there and then, and turns to a tick.
//! - **Program:** the file the desktop's chooser gave (Skaera's
//!   `prompt_for_paths`, through the XDG portal), or one dropped on the
//!   window, and its title. Whether it runs through Proton is read from the
//!   file itself.
//!
//! On the shared `Dialog`: its step's title in its header, Back at the
//! header's start, and × (or, choosing a program, Add) at its end. The ×,
//! Escape, or a click outside closes it.

use super::parts::icon;
use super::root::Cubby;
use crate::theme::Theme;
use cubby_core::Platform;
use cubby_core::sandbox::LET_START_FLATPAKS;
use cubby_proto::{Flatpak, Request, Response};
use skaera::prelude::*;
use skaera::widgets::{
    ActionRow, Button, Dialog, Entry, LinkButton, PreferencesGroup, ResponseAppearance,
};
use skaera::widgets::{TextInput, TextInputEvent};
use skaera::{
    AnyElement, ClipboardItem, Context, Entity, Focusable, FontWeight, PathPromptOptions,
    SharedString, Subscription, Window, div, px,
};
use std::path::{Path, PathBuf};

/// The dialog's state while it's open: which step it's at. Cloned to draw
/// it while it fades out after closing.
#[derive(Clone)]
pub(crate) enum AddGame {
    Choose,
    /// The Flatpak games, once the service has listed them, or why it
    /// couldn't.
    Flatpaks(Option<Result<Vec<Flatpak>, SharedString>>),
    Program(Program),
}

/// A program on its way in.
#[derive(Clone)]
pub(crate) struct Program {
    executable: PathBuf,
    title: Entity<TextInput>,
    platform: Platform,
    /// Shared with the copy drawn while the dialog fades out.
    _title_events: std::rc::Rc<Subscription>,
}

impl Cubby {
    /// Opens the dialog at its first step.
    pub(super) fn add_game(&mut self, _window: &mut Window, cx: &mut Context<'_, Cubby>) {
        self.adding = Some(AddGame::Choose);
        cx.notify();
    }

    /// Goes back to the first step.
    fn add_game_back(&mut self, window: &mut Window, cx: &mut Context<'_, Cubby>) {
        self.adding = Some(AddGame::Choose);
        window.focus(&self.stops.get("add-flatpak", cx));
        cx.notify();
    }

    /// Lists the Flatpak games.
    fn choose_flatpak(&mut self, window: &mut Window, cx: &mut Context<'_, Cubby>) {
        self.adding = Some(AddGame::Flatpaks(None));
        window.focus(&self.stops.get("add-back", cx));
        cx.notify();
        self.flatpak_scroll.set_offset(Default::default());
        self.refresh_flatpaks(cx);
    }

    fn refresh_flatpaks(&mut self, cx: &mut Context<'_, Cubby>) {
        let reply = self
            .store
            .update(cx, |store, cx| store.request(Request::Flatpaks, cx));
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |cubby, cx| {
                // Only if the dialog is still on this step.
                let Some(AddGame::Flatpaks(list)) = cubby.adding.as_mut() else {
                    return;
                };
                match reply {
                    Ok(Response::Flatpaks(found)) => *list = Some(Ok(found)),
                    Ok(_) => {}
                    // Why stays in the dialog: in Cubby's Flatpak it's the
                    // grant it needs, too long to read off a passing notice.
                    Err(err) => *list = Some(Err(err.to_string().into())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Adds the Flatpak `app`; its row turns to a tick.
    fn add_flatpak(&mut self, app: String, cx: &mut Context<'_, Cubby>) {
        if let Some(AddGame::Flatpaks(Some(Ok(list)))) = self.adding.as_mut()
            && let Some(flatpak) = list.iter_mut().find(|flatpak| flatpak.app == app)
        {
            flatpak.added = true;
        }
        cx.notify();
        let reply = self
            .store
            .update(cx, |store, cx| store.request(Request::AddFlatpak(app), cx));
        cx.spawn(async move |this, cx| {
            if let Err(err) = reply.await {
                let _ = this.update(cx, |cubby, cx| {
                    cubby.show_notice(err.to_string().into(), cx);
                    cubby.refresh_flatpaks(cx);
                });
            }
        })
        .detach();
    }

    /// Asks the desktop for a program, then shows it.
    fn choose_program(&mut self, window: &mut Window, cx: &mut Context<'_, Cubby>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Add".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(executable) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |cubby, window, cx| {
                // Unless the dialog was closed meanwhile.
                if cubby.adding.is_some() {
                    cubby.open_add_game(executable, window, cx)
                }
            });
        })
        .detach();
    }

    /// Opens the Program step for `executable`, guessing its title and
    /// platform: from the chooser, or a file dropped on the window.
    pub(super) fn open_add_game(
        &mut self,
        executable: PathBuf,
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        let title = cx.new(|cx| {
            let mut input = TextInput::new(guess_title(&executable), "", cx);
            input.select_all(cx);
            input
        });
        let events = cx.subscribe_in(&title, window, |cubby, _, event, _, cx| match event {
            TextInputEvent::Submitted => cubby.confirm_add_game(cx),
            TextInputEvent::Cancelled => cubby.cancel_add_game(cx),
            TextInputEvent::Changed => cx.notify(),
        });
        window.focus(&title.read(cx).focus_handle(cx));
        self.adding = Some(AddGame::Program(Program {
            platform: guess_platform(&executable),
            executable,
            title,
            _title_events: std::rc::Rc::new(events),
        }));
        cx.notify();
    }

    /// Files dropped on the window: the first is added as a program.
    pub(super) fn drop_files(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        match paths.iter().find(|path| path.is_file()) {
            Some(file) => self.open_add_game(file.clone(), window, cx),
            None if !paths.is_empty() => {
                self.show_notice("Drop the game’s program, not its folder".into(), cx)
            }
            None => {}
        }
    }

    pub(super) fn cancel_add_game(&mut self, cx: &mut Context<'_, Cubby>) {
        self.adding = None;
        cx.notify();
    }

    /// Imports the program. Its page opens when the service answers; a
    /// refusal shows as a notice.
    pub(super) fn confirm_add_game(&mut self, cx: &mut Context<'_, Cubby>) {
        let Some(AddGame::Program(program)) = self.adding.take() else {
            return;
        };
        let title = program.title.read(cx).text().trim().to_owned();
        if title.is_empty() {
            // Nothing to call it: keep the dialog open.
            self.adding = Some(AddGame::Program(program));
            return;
        }
        let request = Request::Import {
            title,
            executable: program.executable,
            platform: program.platform,
        };
        let reply = self
            .store
            .update(cx, |store, cx| store.request(request, cx));
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |cubby, cx| match reply {
                Ok(Response::Imported(game)) => cubby.open_game(game, cx),
                Ok(_) => {}
                Err(err) => cubby.show_notice(err.to_string().into(), cx),
            });
        })
        .detach();
        cx.notify();
    }
}

/// A title from the program's file name: "night_orchard.x86_64" becomes
/// "night orchard". A generic name ("start", "game", "launcher") uses its
/// folder's name instead.
pub(super) fn guess_title(executable: &Path) -> String {
    let stem = executable
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.split('.').next().unwrap_or(name))
        .unwrap_or_default();
    let generic = [
        "start", "game", "launcher", "run", "play", "setup", "main", "app",
    ];
    let name = if generic.contains(&stem.to_lowercase().as_str()) || stem.is_empty() {
        executable
            .parent()
            .and_then(|folder| folder.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or(stem)
    } else {
        stem
    };
    name.replace(['_', '-'], " ").trim().to_owned()
}

/// Windows programs end in .exe, .bat or .msi, or begin as one does
/// ("MZ"); anything else is taken as a Linux build.
pub(super) fn guess_platform(executable: &Path) -> Platform {
    let extension = executable
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_lowercase);
    if matches!(extension.as_deref(), Some("exe" | "bat" | "msi")) {
        return Platform::Windows;
    }
    let mut start = [0; 2];
    let windows = std::fs::File::open(executable)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut start))
        .is_ok_and(|()| &start == b"MZ");
    if windows {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

/// The dialog over a dimmed window, at its step.
pub(super) fn dialog(
    cubby: &Cubby,
    adding: &AddGame,
    phase: super::motion::Phase,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    // What's in it is in the palette for what floats.
    let palette = theme;
    let theme = &skaera::widgets::dialog::content_palette(palette);
    let (title, back, body): (&str, bool, AnyElement) = match adding {
        AddGame::Choose => ("Add game", false, choose(cubby, theme, cx)),
        AddGame::Flatpaks(list) => ("Flatpak", true, flatpaks(cubby, list.as_ref(), theme, cx)),
        AddGame::Program(program) => ("Program", true, program_step(program, theme, cx)),
    };
    let close = cx.entity().downgrade();
    let dialog = Dialog::new("add-game-dialog")
        .title(title)
        .palette(palette)
        .phase(phase)
        .on_close(move |_, cx| {
            let _ = close.update(cx, |cubby, cx| cubby.cancel_add_game(cx));
        })
        .content_width(400.)
        .when(back, |dialog| {
            dialog.header_start(
                skaera::widgets::navigation::back_button(
                    "add-back", None, "back", false, theme, cx,
                )
                .track_focus(&cubby.stops.get("add-back", cx))
                .on_click(cx.listener(|cubby, _, window, cx| cubby.add_game_back(window, cx))),
            )
        });
    // The program's step is a form: Add in the header. The others close.
    let dialog = if matches!(adding, AddGame::Program(_)) {
        let add = cx.entity().downgrade();
        dialog
            .action("confirm-add", "Add", ResponseAppearance::Suggested)
            .on_action(move |_, cx| {
                let _ = add.update(cx, |cubby, cx| cubby.confirm_add_game(cx));
            })
    } else {
        dialog.close_button(true)
    };
    dialog.child(body).into_any_element()
}

/// Two rows to choose between: Flatpak and Program.
fn choose(cubby: &Cubby, theme: &Theme, cx: &mut Context<'_, Cubby>) -> AnyElement {
    let row = |id: &'static str, glyph: &'static str, label: &'static str, line: &'static str| {
        ActionRow::new(label)
            .id(id)
            .subtitle(line)
            .prefix(icon(glyph, 24., theme.accent))
    };
    PreferencesGroup::new()
        .row(
            row(
                "add-flatpak",
                "package",
                "Flatpak",
                "A game installed from Flathub or another remote",
            )
            .on_click(cx.listener(|cubby, _, window, cx| cubby.choose_flatpak(window, cx)))
            .build(theme)
            .track_focus(&cubby.stops.get("add-flatpak", cx)),
        )
        .row(
            row(
                "add-program",
                "file",
                "Program",
                "A game’s program or script on this computer",
            )
            .on_click(cx.listener(|cubby, _, window, cx| cubby.choose_program(window, cx)))
            .build(theme),
        )
        .build(theme)
        .into_any_element()
}

/// The Flatpak games, each with + (or a tick once added).
fn flatpaks(
    cubby: &Cubby,
    list: Option<&Result<Vec<Flatpak>, SharedString>>,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let quiet = |text: SharedString| {
        div()
            .py(px(28.))
            .text_center()
            .text_color(theme.muted)
            .font_weight(FontWeight::NORMAL)
            .child(text)
    };
    let Some(list) = list else {
        return quiet("Looking…".into()).into_any_element();
    };
    let list = match list {
        Ok(list) => list,
        Err(why) => {
            let copy = why.contains(LET_START_FLATPAKS).then(|| {
                Button::new("copy-flatpak-command")
                    .label("Copy command")
                    .build(theme)
                    .debug_selector(|| "copy-flatpak-command".into())
                    .on_click(cx.listener(|cubby, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(LET_START_FLATPAKS.into()));
                        cubby.show_notice("Copied. Paste it into a terminal.".into(), cx);
                    }))
            });
            return div()
                .flex()
                .flex_col()
                .items_center()
                .pb(px(8.))
                .child(quiet(why.clone()).w_full())
                .children(copy)
                .into_any_element();
        }
    };
    if list.is_empty() {
        return quiet("No Flatpak games installed".into()).into_any_element();
    }
    let rows = list.iter().map(|flatpak| {
        let app = flatpak.app.clone();
        let picture = match &flatpak.icon {
            // The app's own icon, as the desktop shows it.
            Some(path) => super::motion::picture(
                skaera::SharedString::from(format!("flatpak-icon-{}", flatpak.app)),
                path,
                32.,
            )
            .size(px(32.))
            .into_any_element(),
            None => icon("gamepad", 24., theme.muted).into_any_element(),
        };
        let id = format!("add-flatpak-{}", flatpak.app);
        let button = Button::new(SharedString::from(id.clone()))
            .circular()
            .icon(if flatpak.added { "check" } else { "plus" })
            .label(if flatpak.added { "Added" } else { "Add" })
            .chosen(flatpak.added)
            .build(theme)
            .debug_selector(move || id.clone())
            .aria_disabled(flatpak.added)
            .when(!flatpak.added, |button| {
                button.on_click(
                    cx.listener(move |cubby, _, _, cx| cubby.add_flatpak(app.clone(), cx)),
                )
            });
        ActionRow::new(flatpak.name.clone())
            .id(format!("flatpak-{}", flatpak.app))
            .prefix(picture)
            .suffix(button)
            .build(theme)
    });
    skaera::widgets::ScrolledWindow::new("flatpak-list", &cubby.flatpak_scroll, &cubby.flatpak_bar)
        .max_height(360.)
        .child(PreferencesGroup::new().rows(rows).build(theme))
        .build(theme)
        .into_any_element()
}

/// The chosen file, its title, and Add.
fn program_step(program: &Program, theme: &Theme, cx: &mut Context<'_, Cubby>) -> AnyElement {
    let file: SharedString = program
        .executable
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .into();
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            PreferencesGroup::new()
                .row(
                    ActionRow::new(file)
                        .id("add-program-file")
                        .prefix(icon("file", 16., theme.muted))
                        .suffix(
                            // Not a web link: it opens the file chooser again.
                            LinkButton::new("change-program", "", "Change")
                                .external(false)
                                .on_click(cx.listener(|cubby, _, window, cx| {
                                    cubby.choose_program(window, cx)
                                }))
                                .build(theme, cx),
                        )
                        .build(theme),
                )
                .build(theme),
        )
        .child(
            Entry::new("add-title", program.title.clone())
                .label("Title")
                .build(theme, cx),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_come_from_the_program_or_its_folder() {
        assert_eq!(
            guess_title(Path::new("/g/night_orchard.x86_64")),
            "night orchard"
        );
        assert_eq!(
            guess_title(Path::new("/g/Quiet Engine/start.sh")),
            "Quiet Engine"
        );
        assert_eq!(
            guess_title(Path::new("/g/Lowland/Lowland-Signal.exe")),
            "Lowland Signal"
        );
    }

    #[test]
    fn windows_programs_are_recognised() {
        assert_eq!(guess_platform(Path::new("/g/a.EXE")), Platform::Windows);
        assert_eq!(guess_platform(Path::new("/g/run.sh")), Platform::Linux);
        assert_eq!(guess_platform(Path::new("/g/game")), Platform::Linux);
        let folder = tempfile::tempdir().unwrap();
        let renamed = folder.path().join("game.bin");
        std::fs::write(&renamed, b"MZ\x90\x00").unwrap();
        assert_eq!(guess_platform(&renamed), Platform::Windows);
    }
}
