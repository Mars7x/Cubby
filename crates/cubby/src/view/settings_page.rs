//! Settings: Skaera's Preferences dialog, as every GNOME app's, with two
//! pages: General (the services' accounts, where games go and how they
//! update, and what new games start with) and Compatibility (what runs
//! Windows games, `compat.rs`).
//!
//! It reads and writes the service's preferences; the account rows are
//! `accounts.rs`.

use super::menu::{MenuAction, MenuRow};
use super::root::Cubby;
use crate::theme::Theme;
use cubby_core::{ByteCount, Preferences};
use skaera::prelude::*;
use skaera::widgets::preferences::{PageTab, dialog::content_width};
use skaera::widgets::{
    ActionRow, Adjustment, ButtonSize, ExpanderRow, PreferencesDialog, PreferencesGroup,
    PreferencesPage, SpinRow, SwitchRow,
};
use skaera::{AnyElement, Context, PathPromptOptions, SharedString, Window, div};

/// Settings' pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsPage {
    General,
    /// What runs Windows games.
    Compatibility,
}

impl SettingsPage {
    const ALL: [SettingsPage; 2] = [SettingsPage::General, SettingsPage::Compatibility];

    fn tab(self) -> PageTab {
        match self {
            SettingsPage::General => PageTab::new("settings-general", "General", "settings"),
            SettingsPage::Compatibility => {
                PageTab::new("settings-compatibility", "Compatibility", "runners")
            }
        }
    }
}

impl Cubby {
    /// Opens Settings at `page`.
    pub(super) fn open_settings(&mut self, page: SettingsPage, cx: &mut Context<'_, Cubby>) {
        if self.settings != Some(page) {
            self.settings_scroll
                .set_offset(skaera::point(skaera::px(0.), skaera::px(0.)));
        }
        self.settings = Some(page);
        cx.notify();
    }

    pub(super) fn close_settings(&mut self, cx: &mut Context<'_, Cubby>) {
        if self.settings.take().is_some() {
            cx.notify();
        }
    }
}

/// The Settings dialog at `page`: its pages down its side, the page's rows
/// beside them, scrolling within.
pub(super) fn dialog(
    cubby: &Cubby,
    page: SettingsPage,
    phase: super::motion::Phase,
    over_art: bool,
    window: &Window,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let across = f32::from(window.viewport_size().width);
    let sheet = skaera::widgets::dialog::is_sheet(window);
    let width = content_width(across, sheet);
    // Over a game's page, which blurs its art, glass (Skaera's surface
    // rule); what's in it in the palette for what floats.
    let palette = super::dialog_palette(theme, over_art);
    let theme = &skaera::widgets::dialog::content_palette(&palette);
    let content = match page {
        SettingsPage::General => body(cubby, width, theme, cx),
        SettingsPage::Compatibility => super::compat::body(cubby, width, theme, cx),
    };
    let shown = SettingsPage::ALL
        .iter()
        .position(|p| *p == page)
        .unwrap_or(0);
    let entity = cx.entity().downgrade();
    let closing = entity.clone();
    PreferencesDialog::new("settings", "Settings")
        .palette(&palette)
        .sheet(sheet)
        .phase(phase)
        .pages(SettingsPage::ALL.map(SettingsPage::tab))
        .shown(shown)
        .scroll(&cubby.settings_scroll)
        .content(
            skaera::div()
                .size_full()
                .relative()
                .child(content)
                .children(cubby.settings_bar.overlay(
                    cubby.settings_scroll.clone(),
                    "settings-scrollbar",
                    theme,
                )),
        )
        .on_page(move |index: &usize, _, cx| {
            if let Some(page) = SettingsPage::ALL.get(*index).copied() {
                let _ = entity.update(cx, |cubby, cx| cubby.open_settings(page, cx));
            }
        })
        .on_close(move |_, cx| {
            let _ = closing.update(cx, |cubby, cx| cubby.close_settings(cx));
        })
        .into_any_element()
}

/// The speed limits offered, in megabytes a second.
const LIMITS: [u64; 4] = [5, 10, 25, 50];

pub(super) fn body(
    cubby: &Cubby,
    page_width: f32,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let Some(preferences) = cubby.store.read(cx).preferences().cloned() else {
        return div().into_any_element();
    };
    let store = cubby.store.clone();
    // A switch row: the whole row toggles, and the change shows when the
    // service confirms it.
    let toggle = |key: SharedString,
                  label: SharedString,
                  detail: SharedString,
                  on: bool,
                  change: &dyn Fn(&mut Preferences)| {
        let (store, mut changed) = (store.clone(), preferences.clone());
        change(&mut changed);
        SwitchRow::new(key.clone(), label, on)
            .subtitle(detail)
            .on_toggle(move |_, _, cx| {
                let changed = changed.clone();
                store.update(cx, |store, cx| store.set_preferences(changed, cx));
            })
            .build(theme)
            .debug_selector(move || format!("preference-{key}"))
    };

    let folder = preferences.install_folder.as_ref().map_or_else(
        || "~/Games".to_owned(),
        |folder| folder.display().to_string(),
    );

    // A switch for each store signed in to: its games update on their own,
    // or wait for the Update button that takes Play's place on their page.
    // A game's own choice (its Settings tab) wins over its store's.
    let updates: Vec<AnyElement> = cubby
        .store
        .read(cx)
        .active_services()
        .map(|service| {
            let (source, name) = (service.source, service.name.clone());
            toggle(
                format!("auto-update-{}", source.key()).into(),
                name.into(),
                "Installs each game's updates as soon as they're out".into(),
                preferences.updates_automatically(source),
                &move |p: &mut Preferences| {
                    let on = p.updates_automatically(source);
                    p.services.entry(source).or_default().updates = Some(!on);
                },
            )
            .into_any_element()
        })
        .collect();
    let games = PreferencesGroup::new()
        .heading("Games")
        .row(
            ActionRow::new("Install new games to")
                .value(folder)
                .suffix(
                    skaera::widgets::Button::new("change-folder")
                        .size(ButtonSize::Small)
                        .label("Change")
                        .build(theme)
                        .debug_selector(|| "change-folder".into())
                        .on_click(cx.listener(|cubby, _, window, cx| {
                            cubby.choose_install_folder(window, cx)
                        })),
                )
                .build(theme),
        )
        .row(speed_limit(cubby, preferences.speed_limit, theme, cx));

    let defaults = &preferences.new_games;
    let overlay = cubby.store.read(cx).offers_tool("MangoHud");
    let new_games = PreferencesGroup::new()
        .heading("New games start with")
        .when(overlay, |group| {
            group.row(toggle(
                "default-mangohud".into(),
                "Frame rate overlay".into(),
                "MangoHud".into(),
                defaults.mangohud,
                &|p| p.new_games.mangohud = !p.new_games.mangohud,
            ))
        })
        .when(overlay && defaults.mangohud, |group| {
            group.row(toggle(
                "default-mangohud-hidden".into(),
                "Start the overlay hidden".into(),
                "Right Shift+Backspace shows it".into(),
                defaults.mangohud_hidden,
                &|p| p.new_games.mangohud_hidden = !p.new_games.mangohud_hidden,
            ))
        })
        .row(toggle(
            "default-gamemode".into(),
            "Full speed while playing".into(),
            "GameMode".into(),
            defaults.gamemode,
            &|p| p.new_games.gamemode = !p.new_games.gamemode,
        ))
        .row(toggle(
            "default-sync".into(),
            "Sync saves to the cloud".into(),
            "Before and after each session".into(),
            defaults.sync_saves,
            &|p| p.new_games.sync_saves = !p.new_games.sync_saves,
        ));

    let mut page = PreferencesPage::new("settings", page_width)
        .track_scroll(&cubby.settings_scroll)
        .group(
            PreferencesGroup::new()
                .heading("Integrations")
                .rows(super::accounts::account_rows(cubby, theme, cx)),
        )
        .group(games);
    if !updates.is_empty() {
        page = page.group(
            PreferencesGroup::new()
                .heading("Automatic updates")
                .rows(updates),
        );
    }
    // How it looks: blur, the one appearance choice Cubby has.
    let appearance = PreferencesGroup::new().heading("Appearance").row(toggle(
        "blur".into(),
        "Blur".into(),
        "A game's art behind its page, and frosted glass over it".into(),
        preferences.blur,
        &|p| p.blur = !p.blur,
    ));
    page.group(new_games)
        .group(appearance)
        .build(theme)
        .into_any_element()
}

/// The download speed limit, as its button shows it.
pub(super) fn speed_limit_label(limit: Option<ByteCount>) -> String {
    match limit {
        None => "No limit".to_owned(),
        Some(limit) => format!("{limit}/s"),
    }
}

/// The limit a switched-on speed limit starts at, in megabytes a second.
const FIRST_LIMIT: u64 = 20;

/// Limit download speed: a switch, and once it's on, how many megabytes a
/// second, in a row under it.
fn speed_limit(
    cubby: &Cubby,
    limit: Option<ByteCount>,
    theme: &Theme,
    cx: &mut Context<'_, Cubby>,
) -> AnyElement {
    let megabytes = limit.map_or(FIRST_LIMIT, |limit| (limit.0 / 1_000_000).max(1));
    let most = SpinRow::new(
        "speed-limit-most",
        "Most per second",
        Adjustment::new(megabytes as f64, 1., 1000.),
    )
    .format(|value| format!("{value} MB/s").into())
    .palette(theme)
    .on_change(cx.listener(|cubby, value: &f64, _, cx| {
        let limit = ByteCount(*value as u64 * 1_000_000);
        cubby.change_preferences(cx, |p| p.speed_limit = Some(limit));
    }));
    ExpanderRow::new(
        "speed-limit",
        "Limit download speed",
        cubby.speed_limit_open,
    )
    .subtitle("For installs and updates")
    .switch(
        limit.is_some(),
        cx.listener(|cubby, on: &bool, _, cx| {
            let limit = on.then_some(ByteCount(FIRST_LIMIT * 1_000_000));
            // Turned on, it opens to say how fast.
            cubby.speed_limit_open = *on;
            cubby.change_preferences(cx, |p| p.speed_limit = limit);
        }),
    )
    .on_expand(cx.listener(|cubby, open: &bool, _, cx| {
        cubby.speed_limit_open = *open;
        cx.notify();
    }))
    .row(most)
    .palette(theme)
    .into_any_element()
}

/// The speed limit menu's rows, with `current` checked. Settings and the
/// Downloads page both open it.
pub(super) fn speed_limit_rows(current: Option<ByteCount>) -> Vec<MenuRow> {
    let mut rows =
        vec![MenuRow::new("No limit", MenuAction::SpeedLimit(None)).checked(current.is_none())];
    for mb in LIMITS {
        let limit = ByteCount(mb * 1_000_000);
        rows.push(
            MenuRow::new(format!("{mb} MB/s"), MenuAction::SpeedLimit(Some(limit)))
                .checked(current == Some(limit)),
        );
    }
    rows
}

impl Cubby {
    /// Asks the desktop for a folder, and makes it where new games install.
    pub(super) fn choose_install_folder(
        &mut self,
        window: &mut skaera::Window,
        cx: &mut Context<'_, Cubby>,
    ) {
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
            let folder = install_path(&folder).await;
            let _ = this.update(cx, |cubby, cx| {
                let Some(mut preferences) = cubby.store.read(cx).preferences().cloned() else {
                    return;
                };
                preferences.install_folder = Some(folder);
                cubby
                    .store
                    .update(cx, |store, cx| store.set_preferences(preferences, cx));
            });
        })
        .detach();
    }

    /// Asks the desktop for the Steam client's folder (option FA), and
    /// keeps it where Cubby reaches it and where the host has it: in the
    /// Flatpak the two differ (decision 0022). A folder without Steam's
    /// library in it is refused, with a word on which to choose.
    pub(super) fn choose_steam_folder(
        &mut self,
        window: &mut skaera::Window,
        cx: &mut Context<'_, Cubby>,
    ) {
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
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            if !path.join("steamapps/libraryfolders.vdf").is_file() {
                let _ = this.update(cx, |cubby, cx| {
                    cubby.show_notice(
                        "That isn't Steam's folder: choose the one with steamapps in it".into(),
                        cx,
                    );
                });
                return;
            }
            let host = host_path(&path).await;
            let _ = this.update(cx, |cubby, cx| {
                let Some(mut preferences) = cubby.store.read(cx).preferences().cloned() else {
                    return;
                };
                preferences.steam_client_folder = Some(cubby_core::ChosenFolder { path, host });
                cubby
                    .store
                    .update(cx, |store, cx| store.set_preferences(preferences, cx));
            });
        })
        .detach();
    }
}

/// Where games go in a folder the file chooser gave: where the host has
/// it, if Cubby reaches it there (a drive it may use, in the Flatpak),
/// which is quicker than through the document portal; else as given.
pub(super) async fn install_path(path: &std::path::Path) -> std::path::PathBuf {
    let host = host_path(path).await;
    if host != path && host.is_dir() {
        host
    } else {
        path.to_owned()
    }
}

/// Where the host has a folder the file chooser gave: for one granted
/// through the document portal (`$XDG_RUNTIME_DIR/doc/ID/name`), what the
/// portal says it is; any other is where it is.
async fn host_path(path: &std::path::Path) -> std::path::PathBuf {
    let documents = std::env::var_os("XDG_RUNTIME_DIR")
        .map(|runtime| std::path::PathBuf::from(runtime).join("doc"));
    let document = documents
        .and_then(|documents| {
            path.strip_prefix(documents)
                .ok()
                .map(std::path::Path::to_owned)
        })
        .and_then(|inside| {
            inside
                .iter()
                .next()
                .map(|id| id.to_string_lossy().into_owned())
        })
        .map(ashpd::documents::DocumentID::from);
    let Some(document) = document else {
        return path.to_owned();
    };
    let found = async {
        let documents = ashpd::documents::Documents::new().await.ok()?;
        let paths = documents
            .host_paths(std::slice::from_ref(&document))
            .await
            .ok()?;
        paths.get(&document).map(|host| host.as_ref().to_owned())
    };
    found.await.unwrap_or_else(|| path.to_owned())
}
