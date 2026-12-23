//! Installing a game: a dialog over the dimmed window (chosen from mockups
//! as option Q) with what it takes (the download, its installed size, and
//! what's left on the drive after), the drives it could go to, each with
//! its room, and the folder, then Install, or Add to queue while another
//! download runs. The × in its corner (where the window's own is), Escape,
//! or a click outside closes it.
//!
//! The same dialog moves an installed game to another drive ("Move…" in
//! its menu): its size and what's left, the drives with the one it's on
//! marked, the folder, then Move.
//!
//! It opens at once: the drives come from this computer, and the sizes,
//! read once per build from its manifest, are fetched when the game's page
//! opens (`Store::prefetch_install`). Over a game's page it's frosted glass
//! tinted like the page, so it takes the art's colour.

use super::parts::icon;
use super::root::Skiff;
use crate::store::InstallPrep;
use crate::theme::Theme;
use skaera::prelude::*;
use skaera::widgets::{
    Button, ButtonSize, CheckRow, Dialog, LevelBar, LevelSegment, LevelTone, PreferencesGroup,
    RadioRow, ToolbarView,
};
use skaera::{AnyElement, Context, FontWeight, PathPromptOptions, SharedString, Window, div, px};
use skiff_core::{ByteCount, Game, GameId, Platform};
use skiff_proto::{Drive, InstallOptions, Request};
use std::path::{Path, PathBuf};

/// Room kept free on a drive beyond the game, as the service keeps it
/// (`skiffd/src/installs.rs`): a drive without it can't be chosen.
const HEADROOM: u64 = 500_000_000;

/// The dialog's state while it's open (cloned to draw it
/// while it fades out after closing).
#[derive(Clone)]
pub(crate) struct Installing {
    game: GameId,
    title: String,
    /// The build chosen: Linux, or Windows through Proton.
    platform: Platform,
    /// The builds the game has, if more than one: the dialog offers them.
    platforms: Vec<Platform>,
    /// The drive chosen, as an index into the options' drives; `None`
    /// follows the default ([`default_drive`]).
    chosen: Option<usize>,
    /// A folder chosen with Change folder, in place of the drive's.
    folder: Option<PathBuf>,
    /// The optional parts ticked, by identifier; `None` follows the
    /// build's defaults.
    parts: Option<Vec<String>>,
    /// Moving the installed game rather than installing it: where it is
    /// and how much room it takes.
    moving: Option<Moving>,
}

/// An installed game being moved.
#[derive(Clone)]
struct Moving {
    from: PathBuf,
    size: ByteCount,
}

/// Whether `free` bytes hold a game of `size` (when known), with the room
/// kept spare.
fn has_room(free: ByteCount, size: Option<ByteCount>) -> bool {
    size.is_none_or(|size| free.0 >= size.0.saturating_add(HEADROOM))
}

/// The drive offered first: the one from Settings if it has room for
/// `size`, else the first that has.
fn default_drive(options: &InstallOptions, size: Option<ByteCount>) -> Option<usize> {
    let room = |index: usize| {
        options
            .drives
            .get(index)
            .is_some_and(|drive| has_room(drive.free, size))
    };
    options
        .chosen
        .filter(|index| room(*index))
        .or_else(|| (0..options.drives.len()).find(|index| room(*index)))
}

impl Installing {
    fn chosen(&self, options: &InstallOptions) -> Option<usize> {
        self.chosen.or_else(|| match &self.moving {
            // Moving: the first other drive with room for it.
            Some(moving) => (0..options.drives.len()).find(|&index| {
                Some(index) != here(options, &moving.from)
                    && has_room(options.drives[index].free, Some(moving.size))
            }),
            None => default_drive(options, self.totals(options).1),
        })
    }

    /// The drive the game is on now, when moving it.
    fn here(&self, options: &InstallOptions) -> Option<usize> {
        self.moving
            .as_ref()
            .and_then(|moving| here(options, &moving.from))
    }

    /// The optional parts ticked: the player's choice, or the build's
    /// defaults.
    fn parts(&self, options: &InstallOptions) -> Vec<String> {
        self.parts.clone().unwrap_or_else(|| {
            options
                .parts
                .iter()
                .filter(|part| part.default)
                .map(|part| part.id.clone())
                .collect()
        })
    }

    /// What installing takes with the parts ticked: the download and the
    /// room, once known.
    fn totals(&self, options: &InstallOptions) -> (Option<ByteCount>, Option<ByteCount>) {
        // Moving: nothing to download, its size as installed.
        if let Some(moving) = &self.moving {
            return (None, Some(moving.size));
        }
        let ticked = self.parts(options);
        let extra = |pick: fn(&skiff_proto::OptionalPart) -> u64| -> u64 {
            options
                .parts
                .iter()
                .filter(|part| ticked.contains(&part.id))
                .map(pick)
                .sum()
        };
        (
            options
                .download
                .map(|base| ByteCount(base.0 + extra(|part| part.download.0))),
            options
                .size
                .map(|base| ByteCount(base.0 + extra(|part| part.size.0))),
        )
    }

    /// Where the game goes: its store's folder in the chosen folder (or
    /// the chosen drive's), then its own.
    fn path(&self, options: &InstallOptions) -> Option<PathBuf> {
        let root = self.folder.clone().or_else(|| {
            self.chosen(options)
                .and_then(|index| options.drives.get(index))
                .map(|drive| drive.root.clone())
        })?;
        Some(skiff_core::install_path(&root, &self.game, &self.title))
    }

    /// The drive the game would go to: the chosen one, or the one holding
    /// a folder chosen by hand.
    fn drive<'a>(&self, options: &'a InstallOptions) -> Option<&'a Drive> {
        match &self.folder {
            Some(folder) => options
                .drives
                .iter()
                .filter(|drive| folder.starts_with(&drive.mount))
                .max_by_key(|drive| drive.mount.components().count()),
            None => self
                .chosen(options)
                .and_then(|index| options.drives.get(index)),
        }
    }
}

/// Which of `options`' drives holds `path`: the one with the longest
/// mount it's under.
fn here(options: &InstallOptions, path: &Path) -> Option<usize> {
    options
        .drives
        .iter()
        .enumerate()
        .filter(|(_, drive)| path.starts_with(&drive.mount))
        .max_by_key(|(_, drive)| drive.mount.components().count())
        .map(|(index, _)| index)
}

impl Skiff {
    /// Opens the dialog to move installed `game` to another drive, and
    /// asks where it could go.
    pub(super) fn open_move(&mut self, game: &Game, cx: &mut Context<'_, Skiff>) {
        let Some(installation) = game.install.installation() else {
            return;
        };
        self.installing = Some(Installing {
            game: game.id.clone(),
            title: game.title.clone(),
            platform: installation.platform,
            platforms: Vec::new(),
            chosen: None,
            folder: None,
            parts: None,
            moving: Some(Moving {
                from: installation.path.clone(),
                size: installation.size,
            }),
        });
        self.install_scroll.set_offset(skaera::Point::default());
        let id = game.id.clone();
        self.store
            .update(cx, |store, cx| store.prepare_install(id, cx));
        cx.notify();
    }

    /// Opens the dialog for `game` at once, and asks again where it could
    /// go (the drives' room may have changed since its page opened).
    pub(super) fn open_install(&mut self, game: &Game, cx: &mut Context<'_, Skiff>) {
        self.installing = Some(Installing {
            game: game.id.clone(),
            title: game.title.clone(),
            platform: game.platforms.first().copied().unwrap_or(Platform::Windows),
            platforms: game.platforms.clone(),
            chosen: None,
            folder: None,
            parts: None,
            moving: None,
        });
        self.install_scroll.set_offset(skaera::Point::default());
        let id = game.id.clone();
        self.store
            .update(cx, |store, cx| store.prepare_install(id, cx));
        cx.notify();
    }

    /// Chooses the build to install, and asks what it takes.
    fn choose_platform(&mut self, platform: Platform, cx: &mut Context<'_, Skiff>) {
        let Some(installing) = self.installing.as_mut() else {
            return;
        };
        if installing.platform == platform {
            return;
        }
        installing.platform = platform;
        let game = installing.game.clone();
        self.store
            .update(cx, |store, cx| store.install_sizes_for(game, platform, cx));
        cx.notify();
    }

    /// Whether the install dialog is open, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn install_open(&self) -> bool {
        self.installing.is_some()
    }

    pub(super) fn close_install(&mut self, cx: &mut Context<'_, Skiff>) {
        self.installing = None;
        cx.notify();
    }

    /// Ticks or unticks an optional part.
    fn toggle_part(&mut self, id: String, cx: &mut Context<'_, Skiff>) {
        let Some(installing) = self.installing.as_ref() else {
            return;
        };
        let store = self.store.read(cx);
        let Some(options) = store
            .install_prep(&installing.game)
            .and_then(|prep| prep.options.as_ref())
        else {
            return;
        };
        let mut parts = installing.parts(options);
        if let Some(at) = parts.iter().position(|part| *part == id) {
            parts.remove(at);
        } else {
            parts.push(id);
        }
        if let Some(installing) = self.installing.as_mut() {
            installing.parts = Some(parts);
        }
        cx.notify();
    }

    fn choose_drive(&mut self, index: usize, cx: &mut Context<'_, Skiff>) {
        if let Some(installing) = self.installing.as_mut() {
            installing.chosen = Some(index);
            installing.folder = None;
            cx.notify();
        }
    }

    /// Asks the desktop for a folder to install into instead.
    fn change_install_folder(&mut self, window: &mut Window, cx: &mut Context<'_, Skiff>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let folder = super::settings_page::install_path(&folder).await;
            let _ = this.update(cx, |skiff, cx| {
                if let Some(installing) = skiff.installing.as_mut() {
                    installing.folder = Some(folder);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Queues the install where chosen, and closes the dialog. A refusal
    /// shows as a notice.
    pub(super) fn confirm_install(&mut self, cx: &mut Context<'_, Skiff>) {
        let Some(installing) = self.installing.as_ref() else {
            return;
        };
        let store = self.store.read(cx);
        let Some(options) = store
            .install_prep(&installing.game)
            .and_then(|prep| prep.options.as_ref())
        else {
            return;
        };
        let Some(path) = installing.path(options) else {
            return;
        };
        if installing
            .drive(options)
            .is_some_and(|drive| !has_room(drive.free, installing.totals(options).1))
        {
            return;
        }
        let request = if installing.moving.is_some() {
            // Not to where it already is.
            if installing.folder.is_none() && installing.chosen(options) == installing.here(options)
            {
                return;
            }
            let Some(to) = path.parent() else {
                return;
            };
            Request::Move {
                game: installing.game.clone(),
                to: to.to_path_buf(),
            }
        } else {
            Request::Install {
                game: installing.game.clone(),
                platform: installing.platform,
                path,
                options: installing.parts(options),
            }
        };
        self.store.update(cx, |store, cx| store.send(request, cx));
        self.close_install(cx);
    }
}

/// The dialog over the dimmed window. `over_art`: a game's page with art
/// is behind it, so it's frosted and tinted like the page.
/// Which build to install, for a game with a Linux and a Windows one: a
/// segmented control (option CP), the choice lit inside one rounded track.
fn platform_choice(
    installing: &Installing,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> Option<AnyElement> {
    if installing.platforms.len() < 2 {
        return None;
    }
    let platforms = installing.platforms.clone();
    let names = |platform: Platform| match platform {
        Platform::Linux => ("build-linux", "Linux"),
        Platform::Windows => ("build-windows", "Proton"),
    };
    let control = platforms
        .iter()
        .fold(
            skaera::widgets::ToggleGroup::new("build-choice").label("Version"),
            |group, &platform| {
                let (id, label) = names(platform);
                group.toggle(skaera::widgets::Toggle::new(id, label))
            },
        )
        .active(
            platforms
                .iter()
                .position(|platform| *platform == installing.platform)
                .unwrap_or(usize::MAX),
        )
        .on_activate(cx.listener({
            let platforms = platforms.clone();
            move |skiff, index: &usize, _, cx| skiff.choose_platform(platforms[*index], cx)
        }));
    Some(
        div()
            .mt(px(10.))
            .flex()
            .child(
                control
                    .build_with(theme, |index, segment| {
                        let (id, _) = names(platforms[index]);
                        segment
                            .debug_selector(move || id.into())
                            .flex_none()
                            .h(px(30.))
                            .px(px(18.))
                            .text_size(skaera::widgets::text::BODY.px())
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .debug_selector(|| "build-choice".into()),
            )
            .into_any_element(),
    )
}

pub(super) fn dialog(
    skiff: &Skiff,
    installing: &Installing,
    phase: super::motion::Phase,
    over_art: bool,
    window: &skaera::Window,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    // The window as it shows: without the margin around a floating one
    // for its shadow and resize edges, which the dialog sits inside.
    let inset = window.client_inset().map_or(0., f32::from);
    let viewport = window.viewport_size();
    let window_height = f32::from(viewport.height) - 2. * inset;
    // Over a game's page, which blurs its art, glass, tinted with the page's
    // colour so the art's colour comes through as on the page (Skaera's
    // surface rule); what's in it in the glass palette.
    let palette = super::dialog_palette(theme, over_art);
    let theme = &skaera::widgets::dialog::content_palette(&palette);
    let prep = skiff
        .store
        .read(cx)
        .install_prep(&installing.game)
        .cloned()
        .unwrap_or_default();

    // Its title is in its header; under it, what to choose.
    let heading = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(if installing.moving.is_some() {
                    "Choose another drive with room for it."
                } else {
                    "Choose a drive with room for it."
                }),
        )
        .children(
            installing
                .moving
                .is_none()
                .then(|| platform_choice(installing, theme, cx))
                .flatten(),
        );

    let (body, footer): (Vec<AnyElement>, Option<AnyElement>) = match &prep.options {
        // The drives come from this computer in a moment.
        None => (
            vec![
                div()
                    .h(px(160.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(skaera::widgets::Spinner::new(
                        "install-drives-loading",
                        18.,
                        theme.muted,
                    ))
                    .into_any_element(),
            ],
            None,
        ),
        Some(options) => {
            let (body, footer) = ready(installing, options, &prep, theme, cx);
            (body, Some(footer))
        }
    };

    let (close, enter) = (cx.entity().downgrade(), cx.entity().downgrade());
    // On the shared dialog's surface, centred in the window as it's laid
    // out, on whole device pixels: its title and × in its header.
    Dialog::new("install")
        .title(if installing.moving.is_some() {
            format!("Move {}", installing.title)
        } else {
            format!("Install {}", installing.title)
        })
        .close_button(true)
        .palette(&palette)
        .phase(phase)
        .on_close(move |_, cx| {
            let _ = close.update(cx, |skiff, cx| skiff.close_install(cx));
        })
        // Enter, until the keyboard is on something of its own.
        .on_enter(move |_, cx| {
            let _ = enter.update(cx, |skiff, cx| skiff.confirm_install(cx));
        })
        .content_width(560.)
        // In a short window the middle scrolls; the heading and Install stay.
        .max_h(px((window_height - 48.).max(320.)))
        // Edge to edge under the header: the middle scrolls the card's full
        // width, its own room inside.
        .flush(true)
        .child({
            // As every page: Skaera's toolbar view. The heading on top and
            // Install along the foot stay; the middle scrolls between them,
            // with the standard shadow under the heading once scrolled and
            // over Install while there's more beneath, both the dialog's
            // full width.
            let view = ToolbarView::new("install-view")
                .top_bar(heading.flex_none().px(px(28.)).pb(px(20.)))
                .content(
                    div()
                        .id("install-body")
                        .debug_selector(|| "install-body".into())
                        .flex_shrink()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&skiff.install_scroll)
                        .px(px(28.))
                        .py(px(4.))
                        .flex()
                        .flex_col()
                        .gap(px(24.))
                        .children(body),
                )
                .scroll(&skiff.install_scroll);
            match footer {
                Some(footer) => {
                    view.bottom_bar(div().flex_none().px(px(28.)).pt(px(20.)).child(footer))
                }
                None => view,
            }
            .build(theme)
            .flex_1()
            .min_h_0()
            .pb(px(28.))
        })
        .into_any_element()
}

/// The dialog's body once the drives are known: what it takes, the drives,
/// the folder, the add-ons, and Install.
fn ready(
    installing: &Installing,
    options: &InstallOptions,
    prep: &InstallPrep,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> (Vec<AnyElement>, AnyElement) {
    let drive = installing.drive(options);
    // With the optional parts ticked.
    let (download, total) = installing.totals(options);
    // A size not read yet shows as "…"; one that couldn't be, as unknown.
    let unknown = if prep.sizes_failed.is_some() {
        "Unknown"
    } else {
        "…"
    };
    let size_text =
        |size: Option<ByteCount>| size.map_or_else(|| unknown.to_owned(), |size| size.to_string());
    // Before the size is known, the drive's free space as it is.
    let left_label: SharedString = match (drive, total) {
        (Some(drive), Some(_)) => format!("Left on {}", drive.name).into(),
        (Some(drive), None) => format!("Free on {}", drive.name).into(),
        (None, _) => "Left after".into(),
    };
    let left = match (drive, total) {
        (Some(drive), Some(size)) => ByteCount(drive.free.0.saturating_sub(size.0)).to_string(),
        (Some(drive), None) => drive.free.to_string(),
        _ => unknown.to_owned(),
    };
    let figure = |label: SharedString, value: String, first: bool| {
        super::parts::readable(format!("figure-{label}"), format!("{label}: {value}"))
            .flex_1()
            .min_w_0()
            .px(px(16.))
            .py(px(12.))
            .when(!first, |cell| cell.border_l_1().border_color(theme.rule))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .truncate()
                    .text_size(skaera::widgets::text::CAPTION.px())
                    .text_color(theme.muted)
                    .font_weight(FontWeight::NORMAL)
                    .child(label),
            )
            .child(
                div()
                    .text_size(skaera::widgets::text::TITLE_4.px())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(value),
            )
    };
    // The three figures side by side on one card.
    let moving = installing.moving.is_some();
    // Moving downloads nothing: its size and what's left.
    let figures = PreferencesGroup::new()
        .parted([div()
            .flex()
            .when(!moving, |row| {
                row.child(figure("Download".into(), size_text(download), true))
            })
            .child(figure(
                if moving { "Size" } else { "Installed size" }.into(),
                size_text(total),
                moving,
            ))
            .child(figure(left_label, left, false))
            .into_any_element()])
        .build(theme)
        .debug_selector(|| "install-figures".into());

    let chosen = installing.chosen(options);
    let rows: Vec<AnyElement> = options
        .drives
        .iter()
        .enumerate()
        .map(|(index, drive)| {
            let is_here = installing.here(options) == Some(index);
            let room = has_room(drive.free, total);
            let picked = installing.folder.is_none() && chosen == Some(index);
            let place = (index + 1, options.drives.len());
            drive_row(
                index,
                place,
                drive,
                (&installing.title, total),
                (room, is_here),
                picked,
                theme,
                cx,
            )
        })
        .collect();

    let path = installing.path(options);
    let folder = div()
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(icon("folder", 16., theme.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::NORMAL)
                .child(
                    path.as_deref()
                        .map(display)
                        .unwrap_or_else(|| "No drive has room for it".to_owned()),
                ),
        )
        .child(
            Button::new("change-install-folder")
                .flat()
                .size(ButtonSize::Small)
                .label("Change folder")
                .build(theme)
                .debug_selector(|| "change-install-folder".into())
                .on_click(
                    cx.listener(|skiff, _, window, cx| skiff.change_install_folder(window, cx)),
                ),
        );

    let to_here = moving
        && installing.folder.is_none()
        && chosen.is_some()
        && chosen == installing.here(options);
    let can = path.is_some() && !to_here && drive.is_none_or(|drive| has_room(drive.free, total));
    let label = if moving {
        "Move"
    } else if options.after.is_some() {
        "Add to queue"
    } else {
        "Install"
    };
    let footer = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .children(
                    options
                        .after
                        .as_ref()
                        .filter(|_| !moving)
                        .map(|title| format!("Starts after {title} finishes")),
                ),
        )
        .child(
            Button::new("confirm-install")
                .primary()
                .icon(if moving { "folder" } else { "download" })
                .label(label)
                .disabled(!can)
                .build(theme)
                .debug_selector(|| "confirm-install".into())
                .when(can, |button| {
                    button.on_click(cx.listener(|skiff, _, _, cx| skiff.confirm_install(cx)))
                }),
        );

    // The build's optional parts, ticked as chosen.
    let ticked = installing.parts(options);
    let parts: Vec<AnyElement> = options
        .parts
        .iter()
        .enumerate()
        // A DLC that's an unlock is always there: nothing to choose.
        .filter(|(_, part)| part.installable)
        .map(|(index, part)| {
            let on = ticked.contains(&part.id);
            let id = part.id.clone();
            CheckRow::new(format!("install-part-{index}"), part.title.clone(), on)
                .subtitle(part.description.clone())
                .suffix(
                    div()
                        .text_size(skaera::widgets::text::SECONDARY.px())
                        .text_color(theme.muted)
                        .font_weight(FontWeight::NORMAL)
                        .child(part.size.to_string()),
                )
                .inset(true)
                .on_toggle(cx.listener(move |skiff, _, _, cx| skiff.toggle_part(id.clone(), cx)))
                .build(theme, cx)
                .into_any_element()
        })
        .collect();
    let add_ons = (!parts.is_empty() && !moving).then(|| {
        PreferencesGroup::new()
            .heading("Add-ons")
            .description("Add or remove them later from the game's page")
            .inset(true)
            .rows(parts)
            .build(theme)
            .debug_selector(|| "install-parts".into())
            .into_any_element()
    });

    let body = vec![
        figures.into_any_element(),
        div()
            .id("install-drives")
            .debug_selector(|| "install-drives".into())
            .role(skaera::Role::RadioGroup)
            .aria_label("Drive")
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(rows)
            .into_any_element(),
        // Where it goes, with the drive it's on; the add-ons after.
        folder.into_any_element(),
    ]
    .into_iter()
    .chain(add_ons)
    .collect();
    (body, footer.into_any_element())
}

/// One drive: its icon, name and where it is, its room (or why it has
/// too little), a bar of what's used and this game's share, and a radio.
#[allow(clippy::too_many_arguments)]
fn drive_row(
    index: usize,
    (position, count): (usize, usize),
    drive: &Drive,
    // The game, and how much room it takes.
    (title, size): (&str, Option<ByteCount>),
    // Whether it has room, and whether the game being moved is on it.
    (room, is_here): (bool, bool),
    chosen: bool,
    theme: &Theme,
    cx: &mut Context<'_, Skiff>,
) -> AnyElement {
    let total = drive.total.0.max(1) as f32;
    let used = drive.total.0.saturating_sub(drive.free.0) as f32 / total;
    let share = size.map_or(0., |size| (size.0 as f32 / total).min(1. - used));
    let note = match size {
        _ if is_here => "Where it is now".to_owned(),
        Some(size) if !room => format!("Needs {size}, {} free", drive.free),
        _ => format!("{} free", drive.free),
    };
    // On it already, the game's share is in what's used.
    let share = if is_here { 0. } else { share };
    let mark = icon(if index == 0 { "home" } else { "drive" }, 20., theme.muted);
    // What's used already, then the game's share: in the accent, or the
    // error colour where it doesn't fit.
    let bar = LevelBar::new(format!("install-drive-{index}-level"))
        .label(format!("{}, {}", drive.name, drive.total))
        .segment(LevelSegment::new("Used", used))
        .segment(
            LevelSegment::new(title.to_owned(), share.max(0.)).tone(if room {
                LevelTone::Accent
            } else {
                LevelTone::Error
            }),
        )
        .build(theme);
    let note = div()
        .text_size(skaera::widgets::text::SECONDARY.px())
        .text_color(if room || is_here {
            theme.muted
        } else {
            theme.error
        })
        .font_weight(FontWeight::NORMAL)
        .child(note);
    // A drive without room for it can't be chosen; its note says why.
    RadioRow::new(
        format!("install-drive-{index}"),
        drive.name.clone(),
        chosen,
        position,
        count,
    )
    .subtitle(drive.hint.clone())
    .prefix(mark)
    .detail(bar)
    .suffix(note)
    .inset(true)
    .disabled(!room || is_here)
    .on_activate(cx.listener(move |skiff, _, _, cx| skiff.choose_drive(index, cx)))
    .build(theme, cx)
    .into_any_element()
}

/// A path as people read it: the home folder as `~`.
fn display(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
