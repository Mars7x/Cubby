//! Starting games and watching them (`cubby-runner` builds the command).
//!
//! A launch is answered once the game's process has started: before that,
//! umu-launcher is installed if it isn't (the pinned release), the Proton
//! build chosen, and for an Epic game a one-time sign-in code fetched,
//! umu's fixes looked up and its cloud saves brought down (`saves.rs`). The
//! game runs in a process group of its own, its output in `logs/GAME.log`;
//! a thread waits for it to exit, then adds the session to its playtime and
//! sends its saves up. Clients hear `GameStarted` and `GameExited`.

use crate::Service;
use cubby_core::{GameId, InstallState, Runner, UnixTime};
use cubby_proto::{Error, ErrorKind, Event, Response, StartProgress, StartStep};
use cubby_runner::{Game, Tools};
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How a game is started.
#[derive(Debug, Default)]
pub(crate) struct Launching {
    /// Arguments after its own (a friend's session to join).
    pub(crate) extra: Vec<String>,
    /// Started even if its cloud saves can't be brought down first (the
    /// player chose to): from the saves here.
    pub(crate) without_saves: bool,
}

impl Service {
    /// Starts `game`.
    pub(crate) fn launch(&self, game: &GameId) -> Result<Response, Error> {
        self.launch_with(game, Launching::default())
    }

    /// Starts `game` as `how` says.
    pub(crate) fn launch_with(&self, game: &GameId, how: Launching) -> Result<Response, Error> {
        if self.running().contains_key(game) {
            return Err(Error::new(ErrorKind::WrongState, "it's already running"));
        }
        if self.changing_files(game) {
            return Err(Error::new(
                ErrorKind::WrongState,
                "its files are being changed: pause the download, or wait for it to finish",
            ));
        }
        if !crate::util::lock(&self.starting).insert(game.clone()) {
            return Err(Error::new(ErrorKind::WrongState, "it's already starting"));
        }
        crate::util::lock(&self.cancelled).remove(game);
        let result = self.launch_now(game, how);
        crate::util::lock(&self.starting).remove(game);
        crate::util::lock(&self.cancelled).remove(game);
        // A restart held back while it started goes ahead if it never ran.
        if !self.running().contains_key(game) {
            self.restart_if_asked();
        }
        // An update held back while it started may run, if it never did.
        if !self.running().contains_key(game) {
            self.wake_runner();
        }
        result
    }

    /// Whether the player stopped `game`'s start ([`Service::stop`]).
    pub(crate) fn start_stopped(&self, game: &GameId) -> bool {
        crate::util::lock(&self.cancelled).contains(game)
    }

    /// An error ending `game`'s start if the player stopped it.
    fn unless_stopped(&self, game: &GameId) -> Result<(), Error> {
        if self.start_stopped(game) {
            return Err(Error::new(
                ErrorKind::Cancelled,
                "stopped before it started",
            ));
        }
        Ok(())
    }

    /// [`Service::launch_with`], once `game` is marked as starting.
    fn launch_now(&self, game: &GameId, how: Launching) -> Result<Response, Error> {
        let (mut entry, defaults) = {
            let library = self.library();
            let entry = library
                .get(game)
                .cloned()
                .ok_or_else(|| crate::service::unknown(game))?;
            (entry, self.preferences().get().new_games.clone())
        };
        let data = self.data_folder()?;
        if entry.game.install.installation().is_none() {
            return Err(Error::new(ErrorKind::WrongState, "it isn't installed"));
        }
        let log_path = self
            .game_log(game)
            .ok_or_else(|| Error::new(ErrorKind::Internal, "this service has no state folder"))?;
        if let Ok(service) = crate::services::find(game.source()) {
            service.check_launch(self, game)?;
            // A service may resolve an externally installed game's program
            // while checking it. Use that freshly recorded program now.
            entry = self
                .library()
                .get(game)
                .cloned()
                .ok_or_else(|| crate::service::unknown(game))?;
        }
        let settings = entry.settings(&defaults);
        // Getting ready shows at once; a failure from here on says the game
        // stopped starting.
        // Shown once its steps are known (`prepare`), all at once.
        let mut progress = StartProgress::default();
        let report = |progress: &StartProgress| {
            self.publish(Event::GameStarting {
                game: game.clone(),
                progress: progress.clone(),
                log: log_path.clone(),
            });
        };
        let result = self.prepare(
            game,
            &entry,
            settings,
            &defaults,
            &data,
            &log_path,
            &mut progress,
            &report,
            how,
        );
        if result.is_err() {
            // What its service readied for it (Steam's client, a token)
            // can go, as when a game exits.
            if let Ok(service) = crate::services::find(game.source()) {
                service.game_exited(self, game);
            }
            self.publish(Event::GameExited {
                game: game.clone(),
                played: Duration::ZERO,
                note: None,
            });
        }
        result
    }

    /// Everything between the request and the game's process: umu, Proton,
    /// the store's arguments, the command; then [`Service::start`].
    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &self,
        game: &GameId,
        entry: &crate::library::Entry,
        settings: cubby_core::GameSettings,
        defaults: &cubby_core::NewGameDefaults,
        data: &Path,
        log_path: &Path,
        progress: &mut StartProgress,
        report: &dyn Fn(&StartProgress),
        how: Launching,
    ) -> Result<Response, Error> {
        let game_mode = settings.gamemode;
        let Launching {
            extra,
            without_saves,
        } = how;
        let InstallState::Installed(installation) = &entry.game.install else {
            return Err(Error::new(ErrorKind::WrongState, "it isn't installed"));
        };
        let path = std::env::var_os("PATH");
        // A native program that lost its runnable bit (a store that didn't
        // mark it) gets it back; the rest of its programs did when its files
        // last changed (`installs.rs`).
        if !matches!(settings.runner, Runner::Proton { .. })
            && let Some(program) = &entry.executable
        {
            make_runnable(program);
        }
        // A Flatpak runs in its own sandbox: `flatpak run <app>`, never
        // through Proton.
        let mut settings = settings;
        // From Cubby's own Flatpak, through `flatpak-spawn --host`, with the
        // user's grant (decision 0022).
        let flatpak_arguments = entry.flatpak.as_ref().map(|app| {
            settings.runner = Runner::Native;
            vec![
                "--host".to_owned(),
                "flatpak".to_owned(),
                "run".to_owned(),
                app.clone(),
            ]
        });
        let executable = match &flatpak_arguments {
            Some(_) if !crate::flatpaks::reachable() => {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    crate::flatpaks::NEEDS_HOST,
                ));
            }
            Some(_) => crate::util::find_in_path("flatpak-spawn", path.as_deref())
                .ok_or_else(|| Error::new(ErrorKind::Store, "Flatpak isn't installed"))?,
            None => entry.executable.clone().ok_or_else(|| {
                Error::new(
                    ErrorKind::Store,
                    "Cubby doesn't know which program starts this game",
                )
            })?,
        };
        let wants_proton = matches!(settings.runner, Runner::Proton { .. });
        let launch_service = crate::services::find(game.source()).ok();
        let service_prefix = launch_service.and_then(|service| service.launch_prefix(self, game));
        let service_proton = launch_service.and_then(|service| service.launch_proton(self, game));
        let default_prefix = crate::saves::default_prefix(data, game);
        if settings.prefix.is_none() {
            settings.prefix = service_prefix;
        }
        let prefix = settings
            .prefix
            .clone()
            .unwrap_or_else(|| default_prefix.clone());
        // Before cloud saves come down into it, so they land where the game
        // will look, however Proton is started.
        if wants_proton {
            crate::runners::ready_prefix_folder(&prefix).map_err(|err| {
                Error::new(
                    ErrorKind::Io,
                    format!("couldn't make the prefix {}: {err}", prefix.display()),
                )
            })?;
        }
        let save_place = self.save_place(game, &prefix, false);
        // Built into Cubby's Flatpak.
        let umu = cubby_runner::umu::find(path.as_deref());
        if wants_proton && umu.is_none() {
            return Err(Error::new(
                ErrorKind::Internal,
                "umu-launcher is missing from Cubby's Flatpak; reinstall Cubby",
            ));
        }
        let (mut proton, mut proton_note) = if wants_proton {
            self.proton_for(&settings.runner, defaults)
        } else {
            (None, None)
        };
        // The build Steam's own settings name for a game it installed, if
        // it can draw on Wayland; else the default runs it (decision 0025).
        match service_proton {
            Some(build) if cubby_runner::proton::has_wayland_driver(&build) => proton = Some(build),
            Some(build) => {
                proton_note = Some(format!(
                    "{} can't draw on Wayland, so GE-Proton runs it",
                    build.file_name().unwrap_or_default().to_string_lossy()
                ));
                proton = None;
            }
            None => {}
        }

        // Every step it takes, known before any begins (option FD).
        let beside = launch_service.and_then(|service| service.beside_client(self, game));
        let tools_due = match (launch_service, beside) {
            (Some(service), Some(_)) if wants_proton => service.client_tools_due(self, game),
            // Without Steam's client (an Epic game), Cubby sets its
            // anti-cheat's runtimes up itself.
            #[cfg(feature = "steam")]
            (_, None) if wants_proton => self.proton_anti_cheat_due(game),
            _ => false,
        };
        // On an ARM computer, an x86 Linux game is translated.
        #[cfg(feature = "steam")]
        let translated = !wants_proton && self.needs_translating(&executable, &installation.path);
        #[cfg(feature = "steam")]
        let translator_due = translated && self.translator_due();
        #[cfg(not(feature = "steam"))]
        let translator_due = false;
        let build = proton.clone().or_else(|| self.default_proton());
        *progress = StartProgress::new(plan(&Foreseen {
            steam: beside == Some(true),
            tools: translator_due
                || wants_proton
                    && beside.is_some()
                    && (build.is_none() || self.steam_runtime().is_none()),
            anti_cheat: tools_due,
            saves: matches!(save_place, Ok(Some(_))),
            libraries: wants_proton && !prefix.join("cubby-install-scripts.txt").exists(),
            shaders: cfg!(feature = "steam") && game.source() == cubby_core::Source::Steam,
            prefix: wants_proton && !crate::runners::prefix_made(&prefix),
            fixes: wants_proton
                && build.as_deref().is_some_and(|build| {
                    cubby_runner::proton::has_fixes_for(build, game.key())
                        && !(beside.is_some()
                            && cubby_runner::proton::fixes_break_under_steam(build))
                }),
        }));
        report(progress);

        // A Steam game runs beside the client Cubby runs hidden, where there
        // is one (decision 0023).
        let hidden_client = match launch_service {
            Some(service) if beside.is_some() => service.ready_client(self, game, &mut |step| {
                if progress.reach(step) {
                    report(progress);
                }
            })?,
            _ => None,
        };
        self.unless_stopped(game)?;
        let translator = None;
        #[cfg(feature = "steam")]
        let translator = if translated {
            if translator_due && progress.reach(StartStep::Tools) {
                report(progress);
            }
            Some(self.translator()?)
        } else {
            translator
        };
        self.unless_stopped(game)?;
        let launch_template =
            launch_service.and_then(|service| service.launch_template(self, game));

        let mut notes_early = Vec::new();
        // Where saves kept through the client's own API go (`bring_down_for_client`).
        let client_root = hidden_client.clone();
        // Started with no Steam client beside it: Cubby sees to what the
        // client would (its anti-cheat's runtimes).
        #[cfg(feature = "steam")]
        let steam_started_without_client = hidden_client.is_none();
        let steam_client = match hidden_client {
            Some(root) if wants_proton => {
                let (build, runtime) = self.beside_steam(&mut proton, data, progress, report)?;
                let environment = launch_service.map_or_else(Vec::new, |service| {
                    service.client_tools(
                        self,
                        game,
                        &mut |step| {
                            if progress.reach(step) {
                                report(progress);
                            }
                        },
                        &mut notes_early,
                    )
                });
                Some(cubby_runner::SteamClient {
                    root,
                    runtime: Some(runtime),
                    without_fixes: cubby_runner::proton::fixes_break_under_steam(&build),
                    environment,
                })
            }
            Some(root) => Some(cubby_runner::SteamClient {
                root,
                ..Default::default()
            }),
            None => None,
        };
        let tools = crate::preferences::find_tools(path.as_deref());
        let tool = |name: &str| {
            tools
                .iter()
                .find(|tool| tool.name == name)
                .and_then(|tool| tool.path.clone())
        };

        let mut store_notes = notes_early;
        // A service's game starts with what the service gives it; an
        // imported game with nothing besides its program.
        let (store, mut store_arguments, umu_id) = match crate::services::find(game.source()) {
            Ok(service) => {
                let (arguments, notes) = service.launch_arguments(self, game, wants_proton);
                store_notes = notes;
                let umu_store = service.umu_store();
                let umu_id = (wants_proton || steam_client.is_some())
                    .then(|| {
                        service
                            .umu_id(game)
                            .or_else(|| cubby_runner::umu::lookup(umu_store, game.key()))
                    })
                    .flatten();
                (Some(umu_store.to_owned()), arguments, umu_id)
            }
            Err(_) => (None, flatpak_arguments.unwrap_or_default(), None),
        };
        store_arguments.extend(extra);
        // Cloud saves come down before the game starts; a failure is noted
        // and the game starts anyway, without sending its saves up after
        // (the cloud may hold newer ones this side never saw).
        let mut notes = store_notes;
        if matches!(save_place, Ok(Some(_))) && progress.reach(StartStep::Saves) {
            report(progress);
        }
        self.unless_stopped(game)?;
        let mut downloading = || {};
        let saves = match save_place {
            Ok(Some(place)) => match self.sync_before(&place, &mut downloading) {
                Ok(note) => {
                    notes.push(note);
                    Some(place)
                }
                // Not started from saves that may be older than the cloud's
                // unless the player says so (option SA).
                Err(err) if !without_saves => return Err(saves_unavailable(&err)),
                Err(err) => {
                    notes.push(format!(
                        "saves: couldn't sync, so they won't be sent up after: {err}"
                    ));
                    None
                }
            },
            Ok(None) => None,
            Err(err) if !without_saves => return Err(saves_unavailable(&err)),
            Err(err) => {
                notes.push(format!("saves: couldn't check them: {err}"));
                None
            }
        };
        // Saves it keeps through its store's client (Steam's API), which
        // that client doesn't bring down for a game it didn't start: the
        // same choice if they can't be had.
        if let (Some(root), Some(cloud)) =
            (&client_root, crate::services::cloud_saves(game.source()))
        {
            match cloud.bring_down_for_client(self, game, root, &prefix) {
                Ok(note) if !note.is_empty() => notes.push(note),
                Ok(_) => {}
                Err(err) if !without_saves => return Err(saves_unavailable(&err)),
                Err(err) => notes.push(format!("saves: couldn't bring the client's down: {err}")),
            }
        }
        self.unless_stopped(game)?;
        // What the game needs installed in its prefix first (Visual C++,
        // DirectX), as its store's own app runs it: once per prefix.
        if wants_proton && let Ok(service) = crate::services::find(game.source()) {
            // A first start in this prefix may download what's shared
            // (Steam's redistributables) first: it shows from the start.
            let first = !prefix.join("cubby-install-scripts.txt").exists();
            if first && progress.reach(StartStep::Libraries) {
                report(progress);
            }
            match service.install_scripts(self, game, &installation.path) {
                Ok(runs) => {
                    let ran = self.run_install_scripts(
                        &runs,
                        &prefix,
                        &settings,
                        &default_prefix,
                        store.clone(),
                        umu_id.clone(),
                        Tools {
                            umu: umu.clone(),
                            umu_folders: self.umu_folders_path(),
                            proton: proton.clone(),
                            steam_client: steam_client.clone(),
                            ..Tools::default()
                        },
                        log_path,
                        &mut || {
                            if progress.reach(StartStep::Libraries) {
                                report(progress);
                            }
                        },
                        &|| self.start_stopped(game),
                    );
                    notes.extend(ran);
                }
                Err(err) => notes.push(format!("redistributables: couldn't check them: {err}")),
            }
        }
        self.unless_stopped(game)?;
        // A folder named with more than ASCII ("Stellar Blade™") is
        // started through a plain-named link to it, kept in the prefix.
        // Workaround: Wine started such a game's process, then the process
        // often couldn't find its own program (c0000135), after failing to
        // turn the name back into a Linux path. Can go once Proton starts
        // a game from such a folder reliably: check by launching Stellar
        // Blade without it, several times, shortly after Cubby starts.
        let linked = if wants_proton {
            match plain_named(&prefix, &installation.path, &executable) {
                Ok(linked) => linked,
                Err(err) => {
                    notes.push(format!(
                        "couldn't link the game's folder by a plain name: {err}"
                    ));
                    None
                }
            }
        } else {
            None
        };
        let executable = linked
            .as_ref()
            .map_or(executable, |(_, executable)| executable.clone());
        // The Windows program that, once running, means the game has
        // started: named by its file, as Wine runs it.
        let program = wants_proton
            .then(|| executable.file_name())
            .flatten()
            .map(|name| name.to_string_lossy().to_lowercase());
        // The name the game's window will go by, for its launcher in the app
        // grid: `steam_app_<id>` where its build names windows so and Wine
        // gets a Steam app id (Steam's own, or umu's numeric one), else its
        // program's (`app_grid.rs`).
        if wants_proton {
            let build = proton.clone().or_else(|| self.default_proton());
            let id = umu_id
                .as_deref()
                .and_then(|id| id.strip_prefix("umu-"))
                .filter(|id| {
                    id.bytes().all(|b| b.is_ascii_digit()) && !id.trim_start_matches('0').is_empty()
                });
            let app_id = build
                .filter(|build| cubby_runner::proton::names_windows_by_steam_app(build))
                .and(id)
                .map(|id| format!("steam_app_{id}"));
            self.started_window_app_id(game, app_id);
        }
        let command = cubby_runner::command(
            &Game {
                executable,
                folder: installation.path.clone(),
                store_arguments,
                settings,
                default_prefix,
                store,
                umu_id,
                launch_template,
            },
            &Tools {
                umu,
                umu_folders: self.umu_folders_path(),
                proton,
                steam_client,
                translator,
                gamescope: tool("Gamescope"),
                mangohud: tool("MangoHud"),
            },
        )
        .map_err(|err| Error::new(ErrorKind::Store, err))?;
        let mut command = command;
        // Without Steam's client beside it (an Epic game), its anti-cheat's
        // runtimes from Cubby, before the player's own variables.
        #[cfg(feature = "steam")]
        if wants_proton && steam_started_without_client {
            if tools_due && progress.reach(StartStep::AntiCheat) {
                report(progress);
            }
            let mut anti_cheat_notes = Vec::new();
            let environment = self.proton_anti_cheat(game, &mut anti_cheat_notes);
            command.environment.splice(0..0, environment);
            command.skipped.extend(anti_cheat_notes);
        }
        // Started in the link, so its working folder has a plain name too;
        // Proton is still told the real folder, which it makes visible.
        if let Some((folder, _)) = linked {
            command.folder = folder;
        }
        // A native game's folders where its saves are placed (`util`);
        // first, so the player's own environment still wins.
        if !wants_proton {
            command
                .environment
                .splice(0..0, crate::util::game_environment());
        }
        #[cfg(feature = "steam")]
        if game.source() == cubby_core::Source::Steam {
            // A step of every Steam game's plan: checked, if there's no work.
            if progress.reach(StartStep::Shaders) {
                report(progress);
            }
            let status = self
                .prepare_steam_shaders(game, &mut command, &mut || {}, &mut |percent| {
                    if progress.percent != Some(percent) {
                        progress.percent = Some(percent);
                        report(progress);
                    }
                })
                .unwrap_or_else(|why| format!("unavailable: {why}"));
            command.skipped.push(format!("shader cache: {status}"));
        }
        command.skipped.extend(proton_note);
        command.skipped.extend(notes);
        self.unless_stopped(game)?;
        self.start(
            game,
            &command,
            log_path,
            progress.clone(),
            wants_proton.then_some(prefix),
            program,
            AroundPlay { saves, game_mode },
        )
    }

    /// The Proton builds installed: in the hidden Steam client's folder
    /// (decision 0024), where umu puts GE-Proton (`UMU_FOLDERS_PATH`,
    /// `runners.rs`), the user's own builds go, and Steam installs its own;
    /// and those from Flathub.
    /// Only builds whose Wine has the Wayland driver: games draw on Wayland
    /// alone (decision 0025).
    pub(crate) fn proton_builds(&self) -> Vec<cubby_runner::ProtonBuild> {
        let mut folders = Vec::new();
        if let Some(shared) = self.folders().and_then(|folders| folders.shared_data()) {
            folders.push(shared.join("Steam/compatibilitytools.d"));
            folders.push(shared.join("Steam/steamapps/common"));
        }
        // Builds installed from Flathub as
        // `com.valvesoftware.Steam.CompatibilityTool` extensions (decision
        // 0022).
        folders.push(PathBuf::from(SANDBOX_COMPATIBILITY_TOOLS));
        cubby_runner::proton_builds(&folders)
            .into_iter()
            .filter(|build| cubby_runner::proton::has_wayland_driver(&build.path))
            .collect()
    }

    /// The newest GE-Proton installed: the build umu runs when none is
    /// chosen ([`cubby_runner::proton::DEFAULT`]).
    pub(crate) fn default_proton(&self) -> Option<PathBuf> {
        self.proton_builds()
            .into_iter()
            .find(|build| cubby_runner::proton::is_default(&build.name))
            .map(|build| build.path)
    }

    /// What a Windows game needs to run beside the hidden Steam client
    /// (decision 0023): its Proton build, as a folder (the one chosen, else
    /// GE-Proton, which umu would have run), and the Steam Linux Runtime
    /// umu keeps, to start Proton in as Steam does. Not through umu: it
    /// keeps games away from Steam (umu's builds run `umu.exe` in place of
    /// Proton's `steam.exe` when umu starts them). Either missing, umu's
    /// set-up fetches them first.
    fn beside_steam(
        &self,
        proton: &mut Option<PathBuf>,
        data: &Path,
        progress: &mut StartProgress,
        report: &dyn Fn(&StartProgress),
    ) -> Result<(PathBuf, PathBuf), Error> {
        // umu may be bringing the runtime up to date just now
        // (`refresh_runners`): the game waits for it rather than start in
        // one half replaced.
        let began = Instant::now();
        while crate::util::lock(&self.setting_up).is_some() && began.elapsed() < SETUP_WITHIN {
            if progress.reach(StartStep::Tools) {
                report(progress);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let found = |proton: &Option<PathBuf>| {
            Some((
                proton.clone().or_else(|| self.default_proton())?,
                self.steam_runtime()?,
            ))
        };
        let (build, runtime) = match found(proton) {
            Some(found) => found,
            None => {
                if progress.reach(StartStep::Tools) {
                    report(progress);
                }
                self.run_setup(data, false)
                    .map_err(|err| Error::new(ErrorKind::Store, err))?;
                found(proton).ok_or_else(|| {
                    Error::new(
                        ErrorKind::Store,
                        "the Steam Linux Runtime or GE-Proton is missing: set up Windows games in Compatibility",
                    )
                })?
            }
        };
        *proton = Some(build.clone());
        Ok((build, runtime))
    }

    /// The Proton build for `runner`: the one the game's settings name, or
    /// else the default for new games; with neither, `None`, and umu runs
    /// GE-Proton, which it fetches and keeps up to date. A named build
    /// that isn't installed also falls back to GE-Proton, with a note for
    /// the log.
    fn proton_for(
        &self,
        runner: &Runner,
        defaults: &cubby_core::NewGameDefaults,
    ) -> (Option<PathBuf>, Option<String>) {
        let named = match runner {
            Runner::Proton { build } => build.clone().or_else(|| defaults.proton.clone()),
            Runner::Native => None,
        };
        let Some(name) = named else {
            return (None, None);
        };
        match self
            .proton_builds()
            .into_iter()
            .find(|build| build.name == name)
        {
            Some(build) => (Some(build.path), None),
            None => (
                None,
                Some(format!(
                    "{name} isn't installed or can't draw on Wayland, so GE-Proton runs it"
                )),
            ),
        }
    }

    /// Runs those of `runs` not yet run in `prefix`, one at a time, each
    /// waited for (at most [`SCRIPT_WITHIN`]), their output in a log beside
    /// the game's; `starting` is called before the first. Returns notes
    /// for the game's log.
    #[allow(clippy::too_many_arguments)]
    fn run_install_scripts(
        &self,
        runs: &[crate::services::ScriptRun],
        prefix: &Path,
        settings: &cubby_core::GameSettings,
        default_prefix: &Path,
        store: Option<String>,
        umu_id: Option<String>,
        tools: Tools,
        log_path: &Path,
        starting: &mut dyn FnMut(),
        stopped: &dyn Fn() -> bool,
    ) -> Vec<String> {
        let done_file = prefix.join("cubby-install-scripts.txt");
        let recorded = std::fs::read_to_string(&done_file).unwrap_or_default();
        let ran = ScriptRecord::read(&recorded);
        let to_run: Vec<&crate::services::ScriptRun> =
            runs.iter().filter(|run| !ran.done(&run.key)).collect();
        if to_run.is_empty() {
            // Checked, even with none to run: later starts aren't first
            // starts (the plan reads this file).
            if !done_file.exists() {
                let _ = std::fs::write(&done_file, "");
            }
            return Vec::new();
        }
        starting();
        let mut notes = Vec::new();
        let script_log = log_path.with_extension("redistributables.log");
        // Only what runs Windows programs: no overlay or nested window for
        // an installer.
        let quiet = cubby_core::GameSettings {
            gamescope: None,
            mangohud: false,
            arguments: Vec::new(),
            ..settings.clone()
        };
        for run in to_run {
            if stopped() {
                break;
            }
            let folder = run
                .program
                .parent()
                .map_or_else(|| prefix.to_path_buf(), Path::to_path_buf);
            let command = match cubby_runner::command(
                &Game {
                    executable: run.program.clone(),
                    folder,
                    store_arguments: run.arguments.clone(),
                    settings: quiet.clone(),
                    default_prefix: default_prefix.to_path_buf(),
                    store: store.clone(),
                    umu_id: umu_id.clone(),
                    launch_template: None,
                },
                &tools,
            ) {
                Ok(command) => command,
                Err(err) => {
                    notes.push(format!("redistributables: {}: {err}", run.key));
                    continue;
                }
            };
            let output = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&script_log);
            let started = std::process::Command::new(&command.program)
                .args(&command.arguments)
                .envs(command.environment.iter().cloned())
                .env_remove_all(&command.unset)
                .current_dir(&command.folder)
                .stdin(Stdio::null())
                .stdout(
                    output
                        .as_ref()
                        .ok()
                        .and_then(|file| file.try_clone().ok())
                        .map_or_else(Stdio::null, Stdio::from),
                )
                .stderr(output.ok().map_or_else(Stdio::null, Stdio::from))
                .process_group(0)
                .spawn();
            let mut child = match started {
                Ok(child) => child,
                Err(err) => {
                    notes.push(format!(
                        "redistributables: couldn't start {}: {err}",
                        run.program.display()
                    ));
                    continue;
                }
            };
            let began = Instant::now();
            let status = loop {
                // Stopped by the player: it ends, unrecorded, so it runs
                // again at the next start.
                if stopped() {
                    crate::util::kill_group(&mut child);
                    return notes;
                }
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) if began.elapsed() > SCRIPT_WITHIN => {
                        crate::util::kill_group(&mut child);
                        break None;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(250)),
                    Err(_) => break None,
                }
            };
            // Done once it worked, or said there was nothing to do
            // ([`installed`]). A failure is tried again at the next start,
            // up to [`SCRIPT_TRIES`] times: a game's installer can fail for
            // what's since changed (one needing Visual C++ that wasn't in
            // yet), and one that always fails mustn't hold up every start.
            let worked = status
                .and_then(|status| status.code())
                .is_some_and(installed);
            let tries = ran.failures(&run.key) + 1;
            let line = if worked || tries >= SCRIPT_TRIES {
                run.key.clone()
            } else {
                format!("{FAILED}{}", run.key)
            };
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&done_file)
            {
                let _ = writeln!(file, "{line}");
            }
            let name = run.program.to_string_lossy().into_owned();
            let again = if worked {
                ""
            } else if tries >= SCRIPT_TRIES {
                ", not trying again"
            } else {
                ", trying again next start"
            };
            notes.push(match status {
                Some(status) => format!(
                    "redistributables: ran {} ({status}){again}",
                    file_name(&name)
                ),
                None => format!(
                    "redistributables: {} didn't finish in time{again}",
                    file_name(&name)
                ),
            });
        }
        notes
    }

    /// Starts `command` for `game` and watches it: its output goes to
    /// `log_path`, read on the way for the steps it reports
    /// ([`step_in`]); it counts as started once its own program runs
    /// (`program`, among this launch's processes), at once for a Linux game
    /// (one without `prefix`, the Windows files a Proton game runs in).
    #[allow(clippy::too_many_arguments)]
    fn start(
        &self,
        game: &GameId,
        command: &cubby_runner::Command,
        log_path: &Path,
        mut progress: StartProgress,
        prefix: Option<PathBuf>,
        program: Option<String>,
        around: AroundPlay,
    ) -> Result<Response, Error> {
        let AroundPlay { saves, game_mode } = around;
        // What's left happens in the game's own process: its prefix being
        // made, its fixes; else the game itself is starting.
        match [StartStep::Prefix, StartStep::Fixes]
            .into_iter()
            .find(|step| progress.plan.contains(step))
        {
            Some(step) => {
                progress.reach(step);
            }
            None => progress.finish(),
        }
        let native = prefix.is_none();
        let running_prefix = prefix.clone();
        if let Some(folder) = log_path.parent() {
            std::fs::create_dir_all(folder).map_err(|err| {
                Error::new(
                    ErrorKind::Io,
                    format!("couldn't create {}: {err}", folder.display()),
                )
            })?;
        }
        let mut log = std::fs::File::create(log_path).map_err(|err| {
            Error::new(
                ErrorKind::Io,
                format!("couldn't create {}: {err}", log_path.display()),
            )
        })?;
        {
            // The sign-in code is the game's, not the log's.
            let shown: Vec<String> = command
                .arguments
                .iter()
                .map(|argument| {
                    if argument.starts_with("-AUTH_PASSWORD=") {
                        "-AUTH_PASSWORD=(hidden)".to_owned()
                    } else {
                        argument.clone()
                    }
                })
                .collect();
            let _ = writeln!(log, "cubbyd: {} {shown:?}", command.program.display());
            for note in &command.skipped {
                let _ = writeln!(log, "cubbyd: {note}");
            }
        }
        let mark = launch_mark(game);
        let mut process = std::process::Command::new(&command.program);
        process
            .args(&command.arguments)
            .envs(command.environment.iter().cloned())
            .env_remove_all(&command.unset)
            .env(LAUNCH_MARK, &mark)
            .current_dir(&command.folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Its own group: closing the window or the service's terminal
            // doesn't take the game with it.
            .process_group(0);
        let watch = Arc::new(Watch {
            game: game.clone(),
            log: Mutex::new(log),
            log_path: log_path.to_owned(),
            progress: Mutex::new(progress),
            started: Mutex::new(native.then(Instant::now)),
            service: self.this(),
        });
        let mut closing = crate::closing::Closing::new(running_prefix.clone());
        let (ready, launched) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("game".into())
            .spawn(move || {
                let Some(service) = watch.service.upgrade() else {
                    return;
                };
                let mut child = match process.spawn() {
                    Ok(child) => child,
                    Err(err) => {
                        let _ = ready.send(Err(Error::new(
                            ErrorKind::Io,
                            format!(
                                "couldn't start {}: {err}",
                                process.get_program().to_string_lossy()
                            ),
                        )));
                        return;
                    }
                };
                service.running().insert(
                    watch.game.clone(),
                    Running {
                        group: child.id(),
                        prefix: running_prefix,
                        mark: Some(mark),
                    },
                );
                if native {
                    service.game_running(&watch.game);
                    if game_mode {
                        watch.full_speed(child.id());
                    }
                } else {
                    watch.report();
                }
                let outputs: Vec<Box<dyn Read + Send>> = [
                    child
                        .stdout
                        .take()
                        .map(|out| Box::new(out) as Box<dyn Read + Send>),
                    child
                        .stderr
                        .take()
                        .map(|out| Box::new(out) as Box<dyn Read + Send>),
                ]
                .into_iter()
                .flatten()
                .collect();
                for output in outputs {
                    let watch = watch.clone();
                    if let Err(err) = std::thread::Builder::new()
                        .name("game-output".into())
                        .spawn(move || watch.read(output))
                    {
                        eprintln!("cubbyd: couldn't start output reader: {err}");
                    }
                }
                let _ = ready.send(Ok(Response::Done));
                drop(service);
                let mut ended = false;
                // Each Windows program it ran, with the most processor time
                // it was seen to use: the busiest opened its window.
                let mut programs: std::collections::HashMap<String, u64> =
                    std::collections::HashMap::new();
                let mut looked = Instant::now();
                // The program last noted as its window's, so the library is
                // only written when that changes.
                let mut noted: Option<String> = None;
                while let Ok(None) = child.try_wait() {
                    if !native && looked.elapsed() >= PROGRAMS_EVERY {
                        looked = Instant::now();
                        if let Some(service) = watch.service.upgrade() {
                            for (program, ticks) in service.windows_programs(&watch.game) {
                                let most = programs.entry(program).or_default();
                                *most = (*most).max(ticks);
                            }
                            // Learned while it plays too, once past its
                            // launcher's start: a launcher made before can
                            // be put right without quitting.
                            let playing_a_while = watch
                                .started()
                                .is_some_and(|at| at.elapsed() >= LEARN_AFTER);
                            let busiest = crate::app_grid::window_program(&programs);
                            if playing_a_while && busiest.is_some() && busiest != noted {
                                noted.clone_from(&busiest);
                                if let Some(program) = busiest {
                                    service.learned_window_program(&watch.game, program);
                                }
                            }
                        }
                    }
                    let waiting = watch.started().is_none();
                    let pid = waiting
                        .then(|| {
                            let service = watch.service.upgrade()?;
                            service.running_game_program(&watch.game, program.as_deref()?)
                        })
                        .flatten();
                    if let Some(pid) = pid.and_then(|pid| u32::try_from(pid).ok()) {
                        *watch.started_mut() = Some(Instant::now());
                        if let Some(service) = watch.service.upgrade() {
                            service.game_running(&watch.game);
                        }
                        if game_mode {
                            watch.full_speed(pid);
                        }
                    }
                    // Shut down but still there: ended as Stop would.
                    if !ended
                        && let Some(service) = watch.service.upgrade()
                        && closing.hung(|| service.processor_time(&watch.game))
                    {
                        ended = true;
                        watch.note("it closed but hung, so what's left of it was ended");
                        let _ = service.stop(&watch.game);
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                // Played until it began to close, however long that took.
                let played = watch.started().map(|at| {
                    closing
                        .began()
                        .unwrap_or_else(Instant::now)
                        .saturating_duration_since(at)
                });
                if let Some(service) = watch.service.upgrade() {
                    if let Some(program) = crate::app_grid::window_program(&programs)
                        && Some(&program) != noted.as_ref()
                    {
                        service.learned_window_program(&watch.game, program);
                    }
                    service.exited(&watch.game, played);
                    if let Some(place) = &saves {
                        let client_uploads = crate::services::cloud_saves(watch.game.source())
                            .is_some_and(|cloud| cloud.client_uploads(&service, &watch.game));
                        let synced = if client_uploads {
                            service.sync_after_client(place)
                        } else {
                            service.sync_after(place)
                        };
                        let note = synced
                            .unwrap_or_else(|err| format!("saves: couldn't send them up: {err}"));
                        watch.note(&note);
                    }
                    // A restart asked for while it played, once its saves
                    // are up.
                    service.restart_if_asked();
                }
            })
            .map_err(|err| Error::new(ErrorKind::Internal, err.to_string()))?;
        launched
            .recv()
            .map_err(|_| Error::new(ErrorKind::Internal, "game watcher stopped before launch"))?
    }

    /// `game`'s own program is running: clients hear.
    fn game_running(&self, game: &GameId) {
        self.publish(Event::GameStarted(game.clone()));
    }

    /// `game` has exited, having played for `played` (`None` if it never
    /// got as far as starting): its playtime grows, and clients hear.
    fn exited(&self, game: &GameId, played: Option<Duration>) {
        self.running().remove(game);
        // An update held back while it was played can run now.
        self.wake_runner();
        if let Ok(service) = crate::services::find(game.source()) {
            service.game_exited(self, game);
        }
        if let Some(played) = played {
            let changed = self.edit_library(|entries| {
                entries.get_mut(game).map(|entry| {
                    entry.game.playtime.total += played;
                    entry.game.playtime.last_played = Some(UnixTime::now());
                    entry.game.clone()
                })
            });
            if let Ok(Some(changed)) = changed {
                self.publish(Event::GameChanged(Box::new(changed)));
            }
        }
        self.publish(Event::GameExited {
            game: game.clone(),
            played: played.unwrap_or_default(),
            note: None,
        });
    }
}

impl Service {}

/// Takes variables out of a command's environment.
trait EnvRemoveAll {
    fn env_remove_all(&mut self, names: &[String]) -> &mut Self;
}

impl EnvRemoveAll for std::process::Command {
    fn env_remove_all(&mut self, names: &[String]) -> &mut Self {
        for name in names {
            self.env_remove(name);
        }
        self
    }
}

/// Makes the file at `path` runnable, if it isn't.
fn make_runnable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path)
        && metadata.is_file()
        && metadata.permissions().mode() & 0o111 == 0
    {
        let mode = metadata.permissions().mode() | 0o755;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
}

/// Restores executable bits that Steam depot manifests omit. A native game
/// may launch programs below its top-level script, so repair shebang scripts
/// and ELF programs (files with a PT_INTERP header), never shared libraries.
pub(crate) fn make_native_programs_runnable(folder: &Path) {
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(kind) if kind.is_file() && is_native_program(&entry.path()) => {
                    make_runnable(&entry.path());
                }
                _ => {}
            }
        }
    }
}

/// Whether `path` is a script, or an ELF program rather than a library.
pub(crate) fn is_native_program(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0; 64];
    let Ok(read) = file.read(&mut header) else {
        return false;
    };
    if header[..read].starts_with(b"#!") {
        return true;
    }
    if read < header.len() || &header[..4] != b"\x7fELF" || header[5] != 1 {
        return false;
    }
    // A little-endian field of the header, which is long enough for every
    // field read (checked above).
    let field = |at: usize, size: usize| {
        header[at..at + size]
            .iter()
            .rev()
            .fold(0u64, |value, byte| value << 8 | u64::from(*byte))
    };
    // Where the program headers are, their size and number: the 32- and
    // 64-bit layouts.
    let (programs, entry_size, count) = match header[4] {
        1 => (field(28, 4), field(42, 2), field(44, 2)),
        2 => (field(32, 8), field(54, 2), field(56, 2)),
        _ => return false,
    };
    if entry_size < 4 || count > 1024 {
        return false;
    }
    let mut kind = [0; 4];
    (0..count).any(|index| {
        file.seek(SeekFrom::Start(programs + index * entry_size))
            .and_then(|_| file.read_exact(&mut kind))
            .is_ok()
            && u32::from_le_bytes(kind) == 3
    })
}

/// The answer when a game's cloud saves couldn't be brought down, `why`.
fn saves_unavailable(why: &str) -> Error {
    Error::new(
        ErrorKind::SavesUnavailable,
        format!("Cubby couldn't get your cloud save ({why})"),
    )
}

/// How long a start waits for umu to finish setting up or updating the
/// runtime.
const SETUP_WITHIN: Duration = Duration::from_secs(10 * 60);

/// Where the Flatpak mounts Proton builds packaged as
/// `com.valvesoftware.Steam.CompatibilityTool` extensions.
const SANDBOX_COMPATIBILITY_TOOLS: &str = "/app/share/steam/compatibilitytools.d";

/// The environment variable marking a launch's processes.
pub(crate) const LAUNCH_MARK: &str = "CUBBY_LAUNCH";

/// How often a Windows game's programs are looked at, to learn which one
/// opens its window (`app_grid.rs`).
const PROGRAMS_EVERY: Duration = Duration::from_secs(10);
/// How long a game plays before the busiest of its programs is taken as
/// its window's: by then its launcher or anti-cheat has handed over.
const LEARN_AFTER: Duration = Duration::from_secs(60);

/// A mark for one launch of `game`, unlike any other launch's.
fn launch_mark(game: &GameId) -> String {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{game}@{at}")
}

/// A game running: its process group, and for a Proton game its Windows
/// files, whose processes (Wine's) may leave the group.
#[derive(Debug, Clone)]
pub(crate) struct Running {
    pub(crate) group: u32,
    pub(crate) prefix: Option<PathBuf>,
    /// The mark in the environment of every process this launch starts
    /// (`CUBBY_LAUNCH`): Stop finds them all by it, those started late
    /// (umu's container comes up seconds in) and in their own sessions too,
    /// and never another launch's.
    pub(crate) mark: Option<String>,
}

/// A game being watched from its start: its log, how getting it ready
/// stands, and when its own program started.
struct Watch {
    game: GameId,
    log: Mutex<std::fs::File>,
    log_path: PathBuf,
    progress: Mutex<StartProgress>,
    started: Mutex<Option<Instant>>,
    service: std::sync::Weak<Service>,
}

impl Watch {
    /// Adds a line of Cubby's own to the game's log.
    fn note(&self, line: &str) {
        let mut log = crate::util::lock(&self.log);
        let _ = writeln!(log, "cubbyd: {line}");
    }

    /// Asks GameMode for full speed for the game's process `pid`, noting
    /// in its log how that went.
    fn full_speed(&self, pid: u32) {
        match crate::game_mode::register(pid) {
            Ok(()) => self.note("GameMode: on for the game"),
            Err(err) => self.note(&format!("GameMode: couldn't turn it on: {err}")),
        }
    }

    fn started(&self) -> Option<Instant> {
        *self.started_mut()
    }

    fn started_mut(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        crate::util::lock(&self.started)
    }

    /// Tells clients how getting it ready stands.
    fn report(&self) {
        let progress = crate::util::lock(&self.progress).clone();
        if let Some(service) = self.service.upgrade() {
            service.publish(Event::GameStarting {
                game: self.game.clone(),
                progress,
                log: self.log_path.clone(),
            });
        }
    }

    /// Copies `output` to the log, line by line, noting each new step while
    /// the game hasn't started.
    fn read(&self, output: Box<dyn Read + Send>) {
        let mut lines = std::io::BufReader::new(output);
        let mut line = Vec::new();
        loop {
            line.clear();
            match lines.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let _ = crate::util::lock(&self.log).write_all(&line);
            if self.started().is_some() {
                continue;
            }
            let line = String::from_utf8_lossy(&line);
            let changed = {
                let mut progress = crate::util::lock(&self.progress);
                if handing_over(&line) {
                    let before = progress.clone();
                    progress.finish();
                    *progress != before
                } else {
                    match step_in(&line) {
                        // umu's general fixes run for every game: only a
                        // game's own, which the plan has, are a step.
                        Some(StartStep::Fixes) if !progress.plan.contains(&StartStep::Fixes) => {
                            false
                        }
                        Some(step) => progress.reach(step),
                        None => false,
                    }
                }
            };
            if changed {
                self.report();
            }
        }
    }
}

/// What's known of a launch before it begins: which steps it will take.
#[derive(Debug, Default, Clone, Copy)]
struct Foreseen {
    /// The hidden Steam client must start (decision 0023).
    steam: bool,
    /// umu, its runtime or GE-Proton must be set up; or, for an x86 Linux
    /// game on ARM, what translates it.
    tools: bool,
    /// An anti-cheat runtime must be installed or updated.
    anti_cheat: bool,
    /// Its cloud saves are synced first.
    saves: bool,
    /// Its prefix's first start: its store's redistributables.
    libraries: bool,
    /// A Steam game: its shader cache is checked.
    shaders: bool,
    /// Its prefix isn't made yet.
    prefix: bool,
    /// Its Proton build has fixes for it.
    fixes: bool,
}

/// The steps a launch takes, in the order they're taken.
fn plan(foreseen: &Foreseen) -> Vec<StartStep> {
    [
        (foreseen.steam, StartStep::Steam),
        (foreseen.tools, StartStep::Tools),
        (foreseen.anti_cheat, StartStep::AntiCheat),
        (foreseen.saves, StartStep::Saves),
        (foreseen.libraries, StartStep::Libraries),
        (foreseen.shaders, StartStep::Shaders),
        (foreseen.prefix, StartStep::Prefix),
        (foreseen.fixes, StartStep::Fixes),
    ]
    .into_iter()
    .filter_map(|(taken, step)| taken.then_some(step))
    .collect()
}

/// Whether a line of Proton's output says it's handing over to the game
/// itself (`Proton: /games/Hike/Hike.exe`): getting ready is done.
fn handing_over(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("Proton: ")
        .is_some_and(|rest| rest.trim_end().to_ascii_lowercase().ends_with(".exe"))
}

/// The step a line of the runner's output reports, if any: umu updating
/// its runtime, Proton creating the prefix, its fixes, winetricks
/// installing libraries.
pub(crate) fn step_in(line: &str) -> Option<StartStep> {
    if line.contains("steamrt") && (line.contains("Downloading") || line.contains("Updating")) {
        Some(StartStep::Runtime)
    } else if line.contains("Proton")
        && (line.contains("Downloading") || line.contains("Extracting"))
    {
        Some(StartStep::Proton)
    } else if line.contains("Upgrading prefix") || line.contains("Creating prefix") {
        Some(StartStep::Prefix)
    } else if line.contains("winetricks")
        && (line.contains("Installing") || line.contains("Using winetricks verb"))
    {
        Some(StartStep::Libraries)
    } else if line.contains("ProtonFixes") {
        Some(StartStep::Fixes)
    } else {
        None
    }
}

/// Where `executable`, in the install `folder`, is reached by a link with a
/// plain ASCII name (in `prefix`'s `cubby-folders`), if `folder`'s path isn't
/// plain ASCII: the link and the program through it. The link is made, or
/// pointed again at `folder`, as needed.
fn plain_named(
    prefix: &Path,
    folder: &Path,
    executable: &Path,
) -> std::io::Result<Option<(PathBuf, PathBuf)>> {
    if folder.to_str().is_some_and(str::is_ascii) {
        return Ok(None);
    }
    let Ok(inside) = executable.strip_prefix(folder) else {
        return Ok(None);
    };
    let name: String = folder
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .collect();
    let name = match name.trim() {
        "" => "game",
        name => name,
    };
    let links = prefix.join("cubby-folders");
    std::fs::create_dir_all(&links)?;
    let link = links.join(name);
    match std::fs::read_link(&link) {
        Ok(target) if target == folder => {}
        Ok(_) => {
            std::fs::remove_file(&link)?;
            std::os::unix::fs::symlink(folder, &link)?;
        }
        Err(_) => std::os::unix::fs::symlink(folder, &link)?,
    }
    let executable = link.join(inside);
    Ok(Some((link, executable)))
}

/// The longest an install script's installer may take.
const SCRIPT_WITHIN: Duration = Duration::from_secs(15 * 60);

/// How many starts an installer that fails is tried at.
const SCRIPT_TRIES: usize = 3;

/// How `cubby-install-scripts.txt` marks a failed try: the run's key after
/// it. A key alone is done.
const FAILED: &str = "failed:";

/// What a prefix's `cubby-install-scripts.txt` says has run.
struct ScriptRecord<'a> {
    lines: Vec<&'a str>,
}

impl<'a> ScriptRecord<'a> {
    fn read(text: &'a str) -> Self {
        ScriptRecord {
            lines: text.lines().collect(),
        }
    }

    /// Whether `key` needs no more running: it worked, or failed its last
    /// try.
    fn done(&self, key: &str) -> bool {
        self.lines.contains(&key)
    }

    /// How many times `key` has failed.
    fn failures(&self, key: &str) -> usize {
        self.lines
            .iter()
            .filter(|line| line.strip_prefix(FAILED) == Some(key))
            .count()
    }
}

/// What the service does around a game's play besides watching it.
struct AroundPlay {
    /// Where its saves are, to send them up after it exits.
    saves: Option<crate::saves::Place>,
    /// Ask GameMode for full speed once its own program runs.
    game_mode: bool,
}

/// Whether an installer's exit `code` means it's in: it worked (0), it did
/// and wants a restart Wine doesn't need (3010, 1641), or that version or a
/// newer one was already there (1638, and 5100 from Visual C++'s).
fn installed(code: i32) -> bool {
    matches!(code, 0 | 1638 | 1641 | 3010 | 5100)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_named_beyond_ascii_is_reached_by_a_plain_link() {
        let root = std::env::temp_dir().join(format!("cubby-plain-{}", std::process::id()));
        let folder = root.join("games/Stellar Blade™");
        let prefix = root.join("prefix");
        std::fs::create_dir_all(folder.join("SB")).unwrap();
        std::fs::create_dir_all(&prefix).unwrap();
        std::fs::write(folder.join("SB.exe"), b"MZ").unwrap();
        let (link, executable) = plain_named(&prefix, &folder, &folder.join("SB.exe"))
            .unwrap()
            .unwrap();
        assert_eq!(link, prefix.join("cubby-folders/Stellar Blade"));
        assert!(executable.to_str().unwrap().is_ascii());
        assert_eq!(std::fs::read(&executable).unwrap(), b"MZ");
        // Again, the same link; a plain folder needs none.
        let again = plain_named(&prefix, &folder, &folder.join("SB.exe")).unwrap();
        assert_eq!(again.unwrap().0, link);
        let plain = root.join("games/Among Us");
        assert!(
            plain_named(&prefix, &plain, &plain.join("Among Us.exe"))
                .unwrap()
                .is_none()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failed_installer_is_tried_again_a_few_times() {
        let text = "playstationpcsdk_3.5#playstationpcsdk_3.5#1\n\
                    failed:ue4#ue4#1\n\
                    failed:ue4#ue4#1\n";
        let record = ScriptRecord::read(text);
        assert!(record.done("playstationpcsdk_3.5#playstationpcsdk_3.5#1"));
        assert!(!record.done("ue4#ue4#1"));
        assert_eq!(record.failures("ue4#ue4#1"), 2);
        assert_eq!(record.failures("vcredist#x64#1"), 0);
        // Worked, wants a restart, or was already there: done. Anything
        // else (a rollback is 1603) is tried again.
        for code in [0, 1638, 1641, 3010, 5100] {
            assert!(installed(code), "{code}");
        }
        assert!(!installed(1603));
        assert!(!installed(1));
    }

    #[test]
    fn the_runners_output_reports_its_steps() {
        assert_eq!(
            step_in("INFO: Downloading steamrt4 (4.0.2026), please wait..."),
            Some(StartStep::Runtime)
        );
        assert_eq!(step_in("INFO: steamrt4 is up to date"), None);
        assert_eq!(
            step_in("INFO: Downloading GE-Proton11-16.tar.gz..."),
            Some(StartStep::Proton)
        );
        assert_eq!(
            step_in("Proton: Upgrading prefix from None to CachyOS-11.0-100 (/p/)"),
            Some(StartStep::Prefix)
        );
        assert_eq!(
            step_in("ProtonFixes[1] INFO: Installing winetricks vcrun2022"),
            Some(StartStep::Libraries)
        );
        assert_eq!(
            step_in("ProtonFixes[1] INFO: Running checks"),
            Some(StartStep::Fixes)
        );
        assert_eq!(step_in("fsync: up and running."), None);
    }

    #[test]
    fn a_windows_path_is_named_by_its_file() {
        assert_eq!(
            file_name("Z:\\games\\Sludge Life\\SludgeLife.exe"),
            "SludgeLife.exe"
        );
    }

    #[test]
    fn nested_native_programs_regain_only_their_executable_bits() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("game");
        let library = root.path().join("library.so");
        let link = root.path().join("linked");
        let mut elf = vec![0u8; 120];
        elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
        elf[32..40].copy_from_slice(&64u64.to_le_bytes());
        elf[54..56].copy_from_slice(&56u16.to_le_bytes());
        elf[56..58].copy_from_slice(&1u16.to_le_bytes());
        elf[64..68].copy_from_slice(&3u32.to_le_bytes());
        std::fs::write(&program, &elf).unwrap();
        elf[64..68].copy_from_slice(&1u32.to_le_bytes());
        std::fs::write(&library, elf).unwrap();
        symlink(&program, &link).unwrap();
        for path in [&program, &library] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }

        make_native_programs_runnable(root.path());

        assert_ne!(
            std::fs::metadata(program).unwrap().permissions().mode() & 0o111,
            0
        );
        assert_eq!(
            std::fs::metadata(library).unwrap().permissions().mode() & 0o111,
            0
        );
    }
}
