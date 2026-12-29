//! The game page's Saves tab: cloud saves, where they're kept, and the
//! backups taken before each sync (decision 0012).

use super::*;
use crate::store::Saves;
use crate::theme::Theme;
use crate::view::format::{clock, since};
use crate::view::navigation::GameTab;
use crate::view::parts::icon;
use crate::view::parts::status_card;
use crate::view::root::Cubby;
use cubby_core::{Game, GameSettings, UnixTime};
use cubby_proto::{BackupReason, SaveNotice, SaveState};
use skaera::prelude::*;
use skaera::widgets::{
    ActionRow, Banner, BannerKind, Button, ButtonSize, PreferencesGroup, SwitchRow,
};
use skaera::widgets::{Tag, TagTone};
use skaera::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

/// The Saves tab, for store games (docs/design.md, "Cloud saves"): where
/// the saves stand, with the action that moves them on; this computer's
/// saves and the store's side by side; then the switch, the backups and
/// the save folder.
pub(super) fn saves(
    cubby: &Cubby,
    game: &Game,
    settings: Option<&GameSettings>,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let column = tab_column(page_width).debug_selector(|| "saves".into());
    let store = cubby.store.read(cx);
    // No service syncs them: those on this computer alone.
    if !store.features(game.id.source()).cloud_saves {
        return local_saves(cubby, game, None, page_width, theme, cx);
    }
    let service = store.service_name(game.id.source());
    let syncing = store.saves_syncing(&game.id);
    let status = match store.saves(&game.id).cloned() {
        None | Some(Saves::Checking) => {
            return column
                .child(status_card(
                    "cloud",
                    "Checking your saves",
                    format!("Asking {service} which saves it keeps for this game."),
                    Some(
                        skaera::widgets::Spinner::new("saves-checking", 18., theme.muted)
                            .into_any_element(),
                    ),
                    theme,
                ))
                .into_any_element();
        }
        Some(Saves::Failed(why)) => {
            let id = game.id.clone();
            let retry = Button::new("saves-retry")
                .size(ButtonSize::Small)
                .label("Try again")
                .build(theme)
                .debug_selector(|| "saves-retry".into())
                .on_click(cx.listener(move |cubby, _, _, cx| {
                    let id = id.clone();
                    cubby
                        .store
                        .update(cx, |store, cx| store.refresh_saves(id, cx));
                }));
            return column
                .child(status_card(
                    "circle-alert",
                    "Couldn’t check your saves",
                    why,
                    Some(retry.into_any_element()),
                    theme,
                ))
                .into_any_element();
        }
        Some(Saves::Known(None)) => {
            let service = service.to_string();
            return local_saves(cubby, game, Some(&service), page_width, theme, cx);
        }
        Some(Saves::Known(Some(status))) => status,
    };
    let now = UnixTime::now();

    // Where they stand, and the action that moves them on.
    let (icon_name, heading, detail, action): (_, String, String, _) = match status.state {
        SaveState::InSync => (
            "check",
            "Your saves are in sync".into(),
            format!("This computer and {service} have the same saves. Cubby checks before you play and sends your saves after you quit."),
            "Sync now",
        ),
        SaveState::CloudNewer => (
            "download",
            format!("{service} has a newer save"),
            "It comes down when you press Play, and this computer’s saves are backed up first.".into(),
            "Bring it down now",
        ),
        SaveState::LocalNewer => (
            "cloud",
            "This computer has newer saves".into(),
            format!("They go up to {service} after you next play, or now."),
            "Send them now",
        ),
        SaveState::NotSynced => (
            "cloud",
            "Not synced on this computer yet".into(),
            "The first sync keeps whichever side is newer, and backs up this computer’s saves before replacing them.".into(),
            "Sync now",
        ),
        SaveState::Empty => (
            "cloud",
            "No saves yet".into(),
            format!("Once you’ve played, your saves go up to {service} when you quit."),
            "Sync now",
        ),
        SaveState::NotInstalled => (
            "cloud",
            format!("{service} keeps this game’s saves"),
            format!("Once it’s installed, your newest save comes down from {service} when you first play."),
            "",
        ),
    };
    let detail: SharedString = match &status.problem {
        Some(problem) => format!("{detail} The last sync didn’t finish: {problem}.").into(),
        None => detail.into(),
    };
    let running = cubby.store.read(cx).is_running(&game.id);
    let action: Option<AnyElement> = if status.state == SaveState::NotInstalled {
        None
    } else if syncing {
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .text_color(theme.muted)
                .child(skaera::widgets::Spinner::new(
                    "saves-syncing",
                    16.,
                    theme.muted,
                ))
                .child("Syncing…")
                .into_any_element(),
        )
    } else if running {
        Some(
            div()
                .text_color(theme.muted)
                .child("Syncs when you quit")
                .into_any_element(),
        )
    } else {
        let id = game.id.clone();
        let sync = move |cubby: &mut Cubby,
                         _: &skaera::ClickEvent,
                         _: &mut skaera::Window,
                         cx: &mut Context<'_, Cubby>| {
            let id = id.clone();
            cubby.store.update(cx, |store, cx| store.sync_saves(id, cx));
        };
        let pressing = matches!(status.state, SaveState::CloudNewer | SaveState::LocalNewer);
        Some(if pressing {
            Button::new("sync-saves-now")
                .primary()
                .label(action)
                .build(theme)
                .debug_selector(|| "sync-saves-now".into())
                .on_click(cx.listener(sync))
                .into_any_element()
        } else {
            Button::new("sync-saves-now")
                .size(ButtonSize::Small)
                .label(action)
                .build(theme)
                .debug_selector(|| "sync-saves-now".into())
                .on_click(cx.listener(sync))
                .into_any_element()
        })
    };
    let card = status_card(icon_name, heading, detail, action, theme);

    // This computer and the cloud, side by side.
    let (here_tag, cloud_tag) = match status.state {
        SaveState::InSync => (Some(("Up to date", true)), Some(("Up to date", true))),
        SaveState::CloudNewer => (Some(("Older", false)), Some(("Newer", true))),
        SaveState::LocalNewer => (Some(("Newer", true)), Some(("Older", false))),
        SaveState::NotSynced | SaveState::Empty | SaveState::NotInstalled => (None, None),
    };
    let tag = |tag: Option<(&'static str, bool)>| {
        tag.map(|(label, strong)| {
            Tag::new(label)
                .tone(if strong {
                    TagTone::Accent
                } else {
                    TagTone::Neutral
                })
                .build(theme)
        })
    };
    let side = |icon_name: &'static str,
                name: SharedString,
                tag: Option<Div>,
                when: Option<UnixTime>,
                none: &'static str,
                from: &str,
                note: String| {
        let (big, small) = match when {
            Some(when) => (since(when, now), format!("{}{from}", clock(when, now))),
            None => (none.to_owned(), String::new()),
        };
        let content = div()
            .py(px(18.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(crate::view::parts::icon(icon_name, 20., theme.text))
                    .child(
                        div()
                            .flex_1()
                            .text_size(skaera::widgets::text::BODY.px())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .children(tag),
            )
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
                            .child("Last saved"),
                    )
                    .child(
                        div()
                            .text_size(skaera::widgets::text::TITLE_3.px())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(big),
                    )
                    .when(!small.is_empty(), |text| {
                        text.child(
                            div()
                                .text_size(skaera::widgets::text::CAPTION.px())
                                .text_color(theme.muted)
                                .font_weight(FontWeight::NORMAL)
                                .child(small),
                        )
                    }),
            )
            .when(!note.is_empty(), |card| {
                card.child(
                    div()
                        .text_size(skaera::widgets::text::CAPTION.px())
                        .text_color(theme.muted)
                        .font_weight(FontWeight::NORMAL)
                        .child(note),
                )
            });
        // Each side on a card of its own.
        div().flex_1().min_w_0().child(
            PreferencesGroup::new()
                .parted([content.into_any_element()])
                .build(theme),
        )
    };
    let files = match status.local_files {
        0 => String::new(),
        1 => "1 save file".to_owned(),
        n => format!("{n} save files"),
    };
    let earlier = match status.cloud_saves.saturating_sub(1) {
        0 => String::new(),
        1 => format!("1 earlier save kept by {service}"),
        n => format!("{n} earlier saves kept by {service}"),
    };
    let from = if status.cloud_from_here {
        ", from this computer"
    } else {
        ", from another device or launcher"
    };
    let installed = status.state != SaveState::NotInstalled;
    let link = if matches!(
        status.state,
        SaveState::NotSynced | SaveState::Empty | SaveState::NotInstalled
    ) {
        theme.rule
    } else {
        theme.accent.opacity(0.6)
    };
    let narrow = page_width < 640.;
    let sides = div()
        .flex()
        .when(narrow, |row| row.flex_col().gap(px(12.)))
        .child(side(
            "monitor",
            "This computer".into(),
            tag(here_tag),
            status.local_saved,
            if installed {
                "No saves yet"
            } else {
                "Not installed"
            },
            "",
            files,
        ))
        .when(!narrow, |row| {
            row.child(
                div()
                    .w(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(div().w_full().h(px(2.)).bg(link)),
            )
        })
        .child(side(
            "cloud",
            format!("{service} cloud").into(),
            tag(cloud_tag),
            status.cloud_saved,
            "No saves yet",
            if status.cloud_saved.is_some() {
                from
            } else {
                ""
            },
            earlier,
        ));

    // The switch, the backups and the folder.
    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(settings) = settings.filter(|_| !always_synced(&game.id)) {
        let on = settings.sync_saves;
        let mut changed = settings.clone();
        changed.sync_saves = !on;
        let (store, id) = (cubby.store.clone(), game.id.clone());
        rows.push(
            SwitchRow::new(
                format!("{}/sync-saves", game.id),
                "Sync this game’s saves",
                on,
            )
            .subtitle("If both sides change, the newer save is used and the other is kept")
            .on_toggle(move |_, _, cx| {
                let changed = changed.clone();
                store.update(cx, |store, cx| store.set_settings(id.clone(), changed, cx));
            })
            .build(theme)
            .debug_selector(|| "saves-switch".into())
            .into_any_element(),
        );
    }
    let folder = status.folder.clone();
    let in_game = game
        .install
        .installation()
        .is_some_and(|installation| folder.starts_with(&installation.path));
    if installed {
        rows.push(
            ActionRow::new("Save files")
                .subtitle(if in_game {
                    "In the game’s own folder"
                } else {
                    "In the game’s Windows folder"
                })
                .suffix(
                    Button::new("open-saves")
                        .size(ButtonSize::Small)
                        .label("Open folder")
                        .build(theme)
                        .debug_selector(|| "open-saves".into())
                        .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                )
                .build(theme)
                .into_any_element(),
        );
    }

    let earlier = (installed || !status.backups.is_empty()).then(|| {
        backups(
            game,
            &status.backups,
            &status.backups_folder,
            installed && !running && !syncing,
            "One is made before a newer save replaces this computer’s, and before a restore",
            theme,
            cx,
        )
    });
    column
        .child(card)
        .child(sides)
        .children(earlier)
        .child(
            PreferencesGroup::new()
                .heading("Settings")
                .rows(rows)
                .build(theme),
        )
        .into_any_element()
}

impl Cubby {
    /// Asks for a folder, and keeps `game`'s saves there.
    fn choose_saves_folder(
        &mut self,
        game: cubby_core::GameId,
        window: &mut skaera::Window,
        cx: &mut Context<'_, Cubby>,
    ) {
        let chosen = cx.prompt_for_paths(skaera::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use this folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |cubby, cx| {
                cubby.set_saves_folder(game, Some(folder), cx)
            });
        })
        .detach();
    }

    /// Keeps `game`'s saves in `folder`, or where the list says.
    fn set_saves_folder(
        &mut self,
        game: cubby_core::GameId,
        folder: Option<std::path::PathBuf>,
        cx: &mut Context<'_, Cubby>,
    ) {
        self.store.update(cx, |store, cx| {
            store.send(cubby_proto::Request::SetSavesFolder { game, folder }, cx)
        });
    }

    /// Backs up `game`'s saves on this computer now; a refusal shows as a
    /// notice.
    fn back_up_saves(&mut self, game: cubby_core::GameId, cx: &mut Context<'_, Cubby>) {
        let reply = self.store.update(cx, |store, cx| {
            store.request(cubby_proto::Request::BackUpSaves(game), cx)
        });
        cx.spawn(async move |this, cx| {
            if let Err(err) = reply.await {
                let _ = this.update(cx, |cubby, cx| {
                    cubby.show_notice(err.to_string().into(), cx)
                });
            }
        })
        .detach();
    }
}

/// A game's saves on this computer alone, when no service syncs them
/// (decision 0020): where they are, found in Ludusavi's list or chosen,
/// with Open folder and Back up now; its backups, each with Restore; and
/// the folder, to choose another. `service`: the game's, which keeps none
/// of its saves.
fn local_saves(
    cubby: &Cubby,
    game: &Game,
    service: Option<&str>,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    use crate::store::LocalSavesState;
    let column = tab_column(page_width).debug_selector(|| "saves".into());
    let store = cubby.store.read(cx);
    let running = store.is_running(&game.id);
    let syncing = store.saves_syncing(&game.id);
    let saves = match store.local_saves(&game.id).cloned() {
        None | Some(LocalSavesState::Checking) => {
            return column
                .child(status_card(
                    "folder",
                    "Looking for your saves",
                    "Finding where this game keeps them on this computer.",
                    Some(
                        skaera::widgets::Spinner::new("saves-checking", 18., theme.muted)
                            .into_any_element(),
                    ),
                    theme,
                ))
                .into_any_element();
        }
        Some(LocalSavesState::Failed(why)) => {
            return column
                .child(status_card(
                    "circle-alert",
                    "Couldn’t look for your saves",
                    why,
                    None,
                    theme,
                ))
                .into_any_element();
        }
        Some(LocalSavesState::Known(None)) => {
            return column
                .child(status_card(
                    "folder",
                    "Its saves show here once it’s installed",
                    "",
                    None,
                    theme,
                ))
                .into_any_element();
        }
        Some(LocalSavesState::Known(Some(saves))) => saves,
    };
    let unsynced = match service {
        Some(service) => {
            format!("{service} doesn’t keep this game’s saves, so they stay on this computer.")
        }
        None => "They stay on this computer.".to_owned(),
    };
    let choose = {
        let id = game.id.clone();
        move |cubby: &mut Cubby, window: &mut skaera::Window, cx: &mut Context<'_, Cubby>| {
            cubby.choose_saves_folder(id.clone(), window, cx)
        }
    };
    let Some(folder) = saves.folder.clone() else {
        return column
            .child(status_card(
                "folder",
                "Cubby doesn’t know where this game keeps its saves",
                format!(
                    "{unsynced} It isn’t in Ludusavi’s list of save locations, or hasn’t saved \
                     yet. Choose its save folder, and Cubby can open it and back it up."
                ),
                Some(
                    Button::new("choose-saves-folder")
                        .size(ButtonSize::Small)
                        .label("Choose folder")
                        .build(theme)
                        .debug_selector(|| "choose-saves-folder".into())
                        .on_click(
                            cx.listener(move |cubby, _, window, cx| choose(cubby, window, cx)),
                        )
                        .into_any_element(),
                ),
                theme,
            ))
            .children((!saves.backups.is_empty()).then(|| {
                backups(
                    game,
                    &saves.backups,
                    &saves.backups_folder,
                    false,
                    "",
                    theme,
                    cx,
                )
            }))
            .into_any_element();
    };
    let detail = match (saves.files, saves.saved) {
        (0, _) => format!("{unsynced} None there yet."),
        (files, Some(saved)) => format!(
            "{unsynced} {files} file{}, last saved {}.",
            if files == 1 { "" } else { "s" },
            ago(Some(saved), UnixTime::now()).to_lowercase()
        ),
        (files, None) => format!(
            "{unsynced} {files} file{}.",
            if files == 1 { "" } else { "s" }
        ),
    };
    let back_up = {
        let id = game.id.clone();
        Button::new("back-up-saves")
            .size(ButtonSize::Small)
            .label("Back up now")
            .build(theme)
            .debug_selector(|| "back-up-saves".into())
            .on_click(cx.listener(move |cubby, _, _, cx| cubby.back_up_saves(id.clone(), cx)))
    };
    let open = {
        let folder = folder.clone();
        Button::new("open-saves")
            .size(ButtonSize::Small)
            .label("Open folder")
            .build(theme)
            .debug_selector(|| "open-saves".into())
            .on_click(move |_, _, cx| cx.open_with_system(&folder))
    };
    let actions = div()
        .flex()
        .gap(px(8.))
        .child(open)
        .when(saves.files > 0 && !running && !syncing, |row| {
            row.child(back_up)
        })
        .into_any_element();
    let card = status_card(
        "folder",
        "Your saves are on this computer",
        detail,
        Some(actions),
        theme,
    );
    let earlier = backups(
        game,
        &saves.backups,
        &saves.backups_folder,
        !running && !syncing,
        "Back up now makes one; the newest ten are kept",
        theme,
        cx,
    );
    let mut folder_row = ActionRow::new("Save folder")
        .subtitle(if saves.chosen {
            "Chosen by you".to_owned()
        } else {
            "Found from Ludusavi’s list of save locations, compiled from PCGamingWiki".to_owned()
        })
        .value(folder.display().to_string())
        .suffix(
            Button::new("choose-saves-folder")
                .size(ButtonSize::Small)
                .label("Change")
                .build(theme)
                .debug_selector(|| "choose-saves-folder".into())
                .on_click(cx.listener(move |cubby, _, window, cx| choose(cubby, window, cx))),
        );
    if saves.chosen {
        let id = game.id.clone();
        folder_row =
            folder_row.suffix(
                Button::new("found-saves-folder")
                    .size(ButtonSize::Small)
                    .label("Find it again")
                    .build(theme)
                    .debug_selector(|| "found-saves-folder".into())
                    .on_click(cx.listener(move |cubby, _, _, cx| {
                        cubby.set_saves_folder(id.clone(), None, cx)
                    })),
            );
    }
    column
        .child(card)
        .child(earlier)
        .child(
            PreferencesGroup::new()
                .heading("Settings")
                .row(folder_row.build(theme))
                .build(theme),
        )
        .into_any_element()
}

/// The backups of this computer's saves (option AD, from mockups), newest
/// first, each with Restore (`restorable`: installed, and not playing or
/// syncing), and their folder. Backups outlast an uninstall; with none,
/// a line saying when one is made.
pub(super) fn backups(
    game: &Game,
    list: &[cubby_proto::SaveBackup],
    folder: &std::path::Path,
    restorable: bool,
    none_yet: &'static str,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let now = UnixTime::now();
    let mut rows: Vec<AnyElement> = list
        .iter()
        .enumerate()
        .map(|(index, backup)| {
            let why = match backup.reason {
                BackupReason::Download => "Before a newer save came down from another device",
                BackupReason::Restore => "Before you restored an earlier save",
                BackupReason::Other => "A copy of this computer’s saves",
                BackupReason::ByHand => "Backed up by you",
            };
            let files = match backup.files {
                1 => format!("1 file, {}", backup.size),
                n => format!("{n} files, {}", backup.size),
            };
            let action: AnyElement = if restorable {
                let (id, backup) = (game.id.clone(), backup.clone());
                Button::new(SharedString::from(format!("restore-backup-{index}")))
                    .size(ButtonSize::Small)
                    .label("Restore")
                    .build(theme)
                    .debug_selector(move || format!("restore-backup-{index}"))
                    .on_click(cx.listener(move |cubby, _, _, cx| {
                        cubby.open_restore(id.clone(), backup.clone(), cx)
                    }))
                    .into_any_element()
            } else {
                div().into_any_element()
            };
            ActionRow::new(clock(backup.made, now))
                .id(format!("backup-{index}"))
                .subtitle(why)
                .prefix(icon("history", 18., theme.muted))
                .value(files)
                .suffix(action)
                .build(theme)
                .into_any_element()
        })
        .collect();
    if rows.is_empty() {
        rows.push(
            ActionRow::new("None yet")
                .subtitle(none_yet)
                .build(theme)
                .into_any_element(),
        );
    } else {
        let folder = folder.to_owned();
        rows.push(
            ActionRow::new("Backups folder")
                .subtitle("The newest ten are kept")
                .suffix(
                    Button::new("see-backups")
                        .size(ButtonSize::Small)
                        .label("Open folder")
                        .build(theme)
                        .debug_selector(|| "see-backups".into())
                        .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                )
                .build(theme)
                .into_any_element(),
        );
    }
    PreferencesGroup::new()
        .heading("Earlier saves from this computer")
        .rows(rows)
        .build(theme)
        .into_any_element()
}

/// What a recent sync did that the player should hear (option AF, from
/// mockups), shown under the title on every tab until dismissed.
pub(super) fn notice_of(cubby: &Cubby, game: &Game, cx: &skaera::App) -> Option<SaveNotice> {
    match cubby.store.read(cx).saves(&game.id) {
        Some(Saves::Known(Some(status))) => status.notice.clone(),
        _ => None,
    }
}

/// The notice for `game`'s saves ([`notice_of`]), with what to do about it.
pub(super) fn save_notice(
    cubby: &Cubby,
    game: &Game,
    notice: &SaveNotice,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> Option<AnyElement> {
    let store = cubby.store.read(cx);
    let notice = notice.clone();
    let running = store.is_running(&game.id);
    let syncing = store.saves_syncing(&game.id);
    let now = UnixTime::now();
    let id = game.id.clone();
    let banner = match notice {
        SaveNotice::UsedNewer { replaced, .. } => {
            let kept = match replaced {
                Some(when) => format!(
                    "This computer’s save from {} is kept in your backups.",
                    crate::view::restore::mid_sentence(clock(when, now))
                ),
                None => "This computer’s saves are kept in your backups.".to_owned(),
            };
            Banner::new(
                "save-notice",
                format!("Used the newer save from another device. {kept}"),
            )
            .icon("swap")
            .button(
                "See backups",
                cx.listener(|cubby, _, _, cx| cubby.choose_tab(GameTab::Saves, cx)),
            )
        }
        SaveNotice::Failed { .. } => {
            let banner = Banner::new(
                "save-notice",
                "Couldn’t sync your saves. The game used the saves on this computer; they sync next time you play, or now.",
            )
            .kind(BannerKind::Error);
            if running || syncing {
                banner
            } else {
                let id = game.id.clone();
                banner.button(
                    "Try again",
                    cx.listener(move |cubby, _, _, cx| {
                        let id = id.clone();
                        cubby.store.update(cx, |store, cx| store.sync_saves(id, cx));
                    }),
                )
            }
        }
    };
    Some(
        banner
            .inset(0.)
            .narrow(cubby.phone())
            .palette(theme)
            .focus_ring(&cubby.ring)
            .on_dismiss(cx.listener(move |cubby, _, _, cx| {
                let id = id.clone();
                cubby
                    .store
                    .update(cx, |store, cx| store.dismiss_save_notice(id, cx));
            }))
            .into_any_element(),
    )
}

/// Whether `game`'s saves always sync, with no switch to turn it off: a
/// Steam game runs beside Steam's hidden client, which
/// sends its saves up as it exits whatever Cubby does. Cubby can't turn
/// that off for one game without changing a setting that roams to the
/// user's other computers (decision 0023), so it always brings them down
/// before a start too.
pub(crate) fn always_synced(game: &cubby_core::GameId) -> bool {
    game.source() == cubby_core::Source::Steam
}
