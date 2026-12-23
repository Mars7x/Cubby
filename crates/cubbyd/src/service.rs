use crate::library::Entry;
use crate::util::lock;
use crate::{Jobs, Library, StoredPreferences};
use cubby_core::{Artwork, ByteCount, Game, GameId, InstallState, Installation, Playtime, Source};
use cubby_proto::{Error, ErrorKind, Event, Request, Response};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use tokio::sync::broadcast;

/// How long the service waits with nothing to do before it exits.
const IDLE_FOR: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// How often it looks.
const IDLE_CHECK: std::time::Duration = std::time::Duration::from_secs(30);
/// How many events a slow subscriber may fall behind before it is
/// disconnected (it reconnects and reloads the library).
const EVENT_BACKLOG: usize = 1024;

/// The service's state and the rules for changing it.
///
/// Connections share one `Service`. [`Service::handle`] answers a request and
/// publishes an [`Event`] for every change, so every subscribed client sees
/// changes made by any other.
#[derive(Debug)]
pub struct Service {
    library: Mutex<Library>,
    jobs: Mutex<Jobs>,
    preferences: Mutex<StoredPreferences>,
    /// What each game service keeps while running (decision 0018).
    pub(crate) services: crate::services::States,
    pub(crate) runner: Mutex<crate::installs::Runner>,
    /// Where it keeps things (`paths.rs`). `None` in tests that launch,
    /// install and keep nothing.
    folders: Option<crate::paths::Folders>,
    /// The games running now.
    running: Mutex<std::collections::HashMap<GameId, crate::launch::Running>>,
    /// The games getting ready to start, before their process runs.
    pub(crate) starting: Mutex<std::collections::HashSet<GameId>>,
    /// Those of [`Self::starting`] the player stopped: their start ends at
    /// its next step.
    pub(crate) cancelled: Mutex<std::collections::HashSet<GameId>>,
    /// Where each game's cloud saves last stood, kept between runs so
    /// [`Request::SaveStatus`] answers at once (`saves.rs`).
    pub(crate) save_statuses: Mutex<Option<crate::saves::KeptStatuses>>,
    /// What's known of games' anti-cheat (`anticheat.rs`).
    pub(crate) anti_cheat: crate::anticheat::State,
    /// The games whose save status is being looked at afresh.
    pub(crate) save_checks: Mutex<std::collections::HashSet<GameId>>,
    /// Games' achievements as last known ([`Request::Achievements`]).
    pub(crate) achievements: crate::kept::Kept<GameId, Option<cubby_proto::Achievements>>,
    /// Games' achievements compared with someone's, as last known
    /// ([`Request::CompareAchievements`]), by the person and the set.
    pub(crate) compared: crate::kept::Kept<(cubby_proto::Person, String), cubby_proto::Compared>,
    /// People's profiles as last known ([`Request::Profile`]).
    pub(crate) profiles: crate::kept::Kept<cubby_proto::Person, cubby_proto::FriendProfile>,
    /// Each service's conversations as last known, while it runs
    /// ([`Request::Conversations`]).
    pub(crate) conversations: crate::kept::Kept<Source, Vec<cubby_proto::Conversation>>,
    /// Each conversation's messages as last known, while it runs
    /// ([`Request::Messages`]).
    pub(crate) messages: crate::kept::Kept<cubby_proto::Chat, Vec<cubby_proto::ChatMessage>>,
    /// When each game playing now started, as its events said: for a
    /// window that opens meanwhile ([`Request::Playing`]).
    playing: Mutex<std::collections::HashMap<GameId, std::time::Instant>>,
    /// How setting up what runs Windows games is going, while it is.
    pub(crate) setting_up: Mutex<Option<cubby_proto::SetupStep>>,
    /// A restart was asked for while a game ran ([`Request::Restart`]): it
    /// happens when the game exits.
    restart_asked: std::sync::atomic::AtomicBool,
    /// The service itself, for threads that outlive a request (a game's).
    me: std::sync::OnceLock<std::sync::Weak<Service>>,
    events: broadcast::Sender<Event>,
    /// Told when a newer window asks this service to make way for its own
    /// ([`Service::step_aside`]).
    stepping_aside: tokio::sync::Notify,
}

impl Service {
    /// A service over `library`.
    pub fn new(library: Library, jobs: Jobs, preferences: StoredPreferences) -> Service {
        Service {
            library: Mutex::new(library),
            jobs: Mutex::new(jobs),
            preferences: Mutex::new(preferences),
            services: crate::services::States::default(),
            runner: Mutex::default(),
            folders: None,
            running: Mutex::default(),
            starting: Mutex::default(),
            cancelled: Mutex::default(),
            playing: Mutex::default(),
            stepping_aside: tokio::sync::Notify::new(),
            restart_asked: std::sync::atomic::AtomicBool::new(false),
            save_statuses: Mutex::default(),
            save_checks: Mutex::default(),
            achievements: crate::kept::Kept::on_disk("achievements-known.json"),
            compared: crate::kept::Kept::on_disk("achievements-compared.json"),
            profiles: crate::kept::Kept::on_disk("profiles.json"),
            conversations: crate::kept::Kept::in_memory(),
            messages: crate::kept::Kept::in_memory(),
            anti_cheat: Default::default(),
            setting_up: Mutex::default(),
            me: std::sync::OnceLock::new(),
            events: broadcast::Sender::new(EVENT_BACKLOG),
        }
    }

    /// The service, with the game services' state as `services` keeps it.
    pub fn with_services(self, services: crate::services::States) -> Service {
        Service { services, ..self }
    }

    /// The service, keeping things in `folders`.
    pub fn with_folders(self, folders: crate::paths::Folders) -> Service {
        Service {
            folders: Some(folders),
            ..self
        }
    }

    /// The service, shared, as connections and threads hold it.
    pub fn shared(self) -> std::sync::Arc<Service> {
        let shared = std::sync::Arc::new(self);
        let _ = shared.me.set(std::sync::Arc::downgrade(&shared));
        shared
    }

    /// Tells clients `source`'s account changed: signed in or out, or its
    /// client's.
    pub(crate) fn account_changed(&self, source: cubby_core::Source) {
        if let Ok(service) = crate::services::find(source) {
            self.publish(Event::AccountChanged(source, service.account(self)));
        }
    }

    /// Its folders, where it keeps things; `None` in tests.
    pub(crate) fn folders(&self) -> Option<&crate::paths::Folders> {
        self.folders.as_ref()
    }

    /// Its data folder (`Folders::data`): one in every service but the
    /// tests'.
    pub(crate) fn data_folder(&self) -> Result<std::path::PathBuf, Error> {
        self.folders()
            .map(|folders| folders.data.clone())
            .ok_or_else(|| Error::new(ErrorKind::Internal, "this service has no data folder"))
    }

    /// Its data folder (`Folders::data`), if it has one.
    pub(crate) fn data(&self) -> Option<&std::path::Path> {
        self.folders().map(|folders| folders.data.as_path())
    }

    /// Its cache folder (`Folders::cache`), if it has one.
    pub(crate) fn cache(&self) -> Option<&std::path::Path> {
        self.folders().map(|folders| folders.cache.as_path())
    }

    /// Its state folder (`Folders::state`), if it has one.
    pub(crate) fn state(&self) -> Option<&std::path::Path> {
        self.folders().map(|folders| folders.state.as_path())
    }

    /// Where a game's log goes: `state/logs/GAME.log`.
    pub(crate) fn game_log(&self, game: &GameId) -> Option<std::path::PathBuf> {
        Some(
            self.state()?
                .join("logs")
                .join(format!("{}.log", crate::util::file_safe(&game.to_string()))),
        )
    }

    /// A handle to the service for a thread of its own.
    pub(crate) fn this(&self) -> std::sync::Weak<Service> {
        self.me.get().cloned().unwrap_or_default()
    }

    pub(crate) fn running(
        &self,
    ) -> MutexGuard<'_, std::collections::HashMap<GameId, crate::launch::Running>> {
        lock(&self.running)
    }

    /// Whether `game` is being played or started.
    pub(crate) fn playing(&self, game: &GameId) -> bool {
        self.running().contains_key(game) || lock(&self.starting).contains(game)
    }

    /// A newer window speaks a protocol this service doesn't: it makes way
    /// for the window's own service, unless a game is running or starting
    /// (whose playtime and saves it would lose), or what runs games is being
    /// set up. A window can't stop it any other way from a Flatpak sandbox,
    /// where it can't see this process (decision 0022). Downloads resume in
    /// the new service.
    pub(crate) fn step_aside(&self) -> bool {
        let busy = !self.running().is_empty()
            || !lock(&self.starting).is_empty()
            || lock(&self.setting_up).is_some();
        if busy {
            return false;
        }
        self.stepping_aside.notify_one();
        true
    }

    /// Restarts as asked ([`Request::Restart`]) if no game is running or
    /// starting and nothing's being set up: windows hear, then the service
    /// stops (downloads carry on in the next). Otherwise it waits, and
    /// [`Service::exited`] asks again.
    pub(crate) fn restart_if_asked(&self) {
        use std::sync::atomic::Ordering;
        if !self.restart_asked.load(Ordering::SeqCst) {
            return;
        }
        let busy = !self.running().is_empty()
            || !lock(&self.starting).is_empty()
            || lock(&self.setting_up).is_some();
        if busy {
            return;
        }
        self.restart_asked.store(false, Ordering::SeqCst);
        self.publish(Event::Restarting);
        self.stepping_aside.notify_one();
    }

    /// The daemon is stopping: what it started for games and that would
    /// outlive it (Steam's hidden client) quits. Blocks until it has.
    pub fn shut_down(&self) {
        #[cfg(feature = "steam")]
        self.shut_down_hidden_steam(None);
    }

    /// Whether a window is watching: subscribed to the service's changes.
    pub(crate) fn watched(&self) -> bool {
        self.events.receiver_count() > 0
    }

    /// Whether the service has nothing to do: no window watching, no game
    /// playing or starting, nothing being set up, no download waiting or
    /// running (a paused one waits for the user), and no installed game that
    /// updates on its own, which it would watch for updates for.
    pub(crate) fn idle(&self) -> bool {
        if self.watched()
            || !self.running().is_empty()
            || !lock(&self.starting).is_empty()
            || lock(&self.setting_up).is_some()
        {
            return false;
        }
        let working = self.jobs().list().iter().any(|job| {
            matches!(
                job.state,
                cubby_core::JobState::Queued | cubby_core::JobState::Running(_)
            )
        });
        if working {
            return false;
        }
        let preferences = self.preferences().get().clone();
        !self.library().entries().any(|entry| {
            entry.game.install.installation().is_some()
                && entry.game.id.source() != Source::Imported
                && preferences.updates_game(
                    entry.game.id.source(),
                    &entry.settings(&preferences.new_games),
                )
        })
    }

    /// Completes once the service has had nothing to do ([`Service::idle`])
    /// for [`IDLE_FOR`], looked at every [`IDLE_CHECK`]. A window starts it
    /// again when it opens.
    pub async fn idle_for_long(&self) {
        let mut since: Option<std::time::Instant> = None;
        loop {
            tokio::time::sleep(IDLE_CHECK).await;
            if !self.idle() {
                since = None;
                continue;
            }
            if since.get_or_insert_with(std::time::Instant::now).elapsed() >= IDLE_FOR {
                return;
            }
        }
    }

    /// Completes once the service has stepped aside.
    pub async fn stepped_aside(&self) {
        self.stepping_aside.notified().await;
    }

    /// A stream of every change from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Answers one request. `Hello` and `Subscribe` belong to the connection
    /// and are handled there.
    pub fn handle(&self, request: Request) -> Result<Response, Error> {
        match request {
            Request::Hello { .. } | Request::Subscribe => Err(Error::new(
                ErrorKind::Invalid,
                "Hello and Subscribe are handled by the connection",
            )),
            Request::Library => Ok(Response::Library(self.library().games().cloned().collect())),
            Request::Restart => {
                self.restart_asked
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                self.restart_if_asked();
                Ok(Response::Done)
            }
            Request::Refresh => {
                for service in crate::services::all() {
                    service.refresh(self);
                }
                Ok(Response::Done)
            }
            Request::CheckUpdates => {
                // Every store is asked, though one fails; the first failure
                // is the answer.
                let mut failed = None;
                for service in crate::services::all() {
                    if let Err(err) = service.check_updates(self) {
                        failed.get_or_insert(err);
                    }
                }
                failed.map_or(Ok(Response::Done), Err)
            }
            Request::SetFavourite { game, favourite } => {
                self.change(&game, |entry| entry.game.favourite = favourite)?;
                Ok(Response::Done)
            }
            Request::Import {
                title,
                executable,
                platform,
            } => self.import(title, &executable, platform),
            Request::Flatpaks if !crate::flatpaks::reachable() => Err(Error::new(
                ErrorKind::Unsupported,
                crate::flatpaks::NEEDS_HOST,
            )),
            Request::Flatpaks => Ok(Response::Flatpaks(self.flatpaks())),
            Request::AddFlatpak(app) => self.add_flatpak(&app),
            Request::Forget(game) => self.forget(&game),
            Request::Settings(game) => {
                let library = self.library();
                let entry = library.get(&game).ok_or_else(|| unknown(&game))?;
                let defaults = self.preferences().get().new_games.clone();
                Ok(Response::Settings(entry.settings(&defaults)))
            }
            Request::SetSettings(game, settings) => {
                self.change(&game, |entry| entry.settings = Some(settings.clone()))?;
                self.publish(Event::SettingsChanged(game, settings));
                // Set to update on its own, one waiting goes now.
                self.queue_updates();
                Ok(Response::Done)
            }
            Request::Jobs => Ok(Response::Jobs(self.jobs().list().to_vec())),
            Request::AntiCheat(game) => self.anti_cheat(&game),
            #[cfg(feature = "steam")]
            Request::News(game) if game.source() == cubby_core::Source::Steam => {
                self.steam_news(&game)
            }
            Request::News(_) => Ok(Response::News(Vec::new())),
            #[cfg(feature = "steam")]
            Request::Workshop(game) if game.source() == cubby_core::Source::Steam => {
                self.steam_workshop(&game)
            }
            Request::Workshop(_) => Ok(Response::Workshop(None)),
            Request::Playing => Ok(Response::Playing(
                lock(&self.playing)
                    .iter()
                    .map(|(game, since)| (game.clone(), since.elapsed()))
                    .collect(),
            )),
            Request::Preferences => Ok(Response::Preferences(self.preferences().get().clone())),
            Request::SetPreferences(preferences) => {
                self.preferences().set(preferences.clone()).map_err(|err| {
                    Error::new(ErrorKind::Io, format!("couldn't save preferences: {err}"))
                })?;
                crate::installs::set_speed_limit(preferences.speed_limit);
                self.publish(Event::PreferencesChanged(preferences));
                for service in crate::services::all() {
                    service.preferences_changed(self);
                }
                // A store's games set to update on their own: those waiting
                // go now.
                self.queue_updates();
                Ok(Response::Done)
            }
            Request::Tools => Ok(Response::Tools(crate::preferences::find_tools(
                std::env::var_os("PATH").as_deref(),
            ))),
            Request::ProtonBuilds => Ok(Response::ProtonBuilds(
                self.proton_builds()
                    .into_iter()
                    .map(|build| build.name)
                    .collect(),
            )),
            Request::Pause(id) => {
                let job = self.jobs().pause(id)?;
                self.stop_job(id);
                self.publish(Event::JobChanged(job));
                Ok(Response::Done)
            }
            Request::Resume(id) => {
                let job = self.jobs().resume(id)?;
                self.publish(Event::JobChanged(job));
                self.wake_runner();
                Ok(Response::Done)
            }
            Request::Cancel(id) => {
                self.cancel_job(id)?;
                Ok(Response::Done)
            }
            Request::Reorder { job, before } => {
                let order = self.jobs().reorder(job, before)?;
                self.publish(Event::JobOrder(order));
                Ok(Response::Done)
            }
            Request::Services => Ok(Response::Services(
                crate::services::all()
                    .iter()
                    .map(|service| service.info())
                    .collect(),
            )),
            Request::Account(source) => Ok(Response::Account(
                crate::services::find(source)?.account(self),
            )),
            Request::SignInClient(source) => crate::services::find(source)?.sign_in_client(self),
            Request::SignInUrl(source) => crate::services::find(source)?.sign_in_url(self),
            Request::SignIn { source, code } => crate::services::find(source)?.sign_in(self, &code),
            Request::SignOut(source) => crate::services::find(source)?.sign_out(self),
            Request::BeginSignIn { source, with } => {
                crate::services::find(source)?.begin_sign_in(self, with)
            }
            Request::SignInCode { source, code } => {
                crate::services::find(source)?.sign_in_code(self, &code)
            }
            Request::CancelSignIn(source) => crate::services::find(source)?.cancel_sign_in(self),
            Request::Install {
                game,
                platform,
                path,
                options,
            } => self.queue(cubby_core::JobKind::Install {
                game,
                platform,
                path,
                options,
            }),
            Request::ChangeAddOns { game, options } => {
                self.queue(cubby_core::JobKind::ChangeAddOns { game, options })
            }
            Request::Update(game) => self.queue(cubby_core::JobKind::Update { game }),
            Request::Verify(game) => self.queue(cubby_core::JobKind::Verify { game }),
            Request::Move { game, to } => self.queue(cubby_core::JobKind::Move { game, to }),
            Request::Uninstall { game, with_data } => {
                self.queue(cubby_core::JobKind::Uninstall { game, with_data })
            }
            Request::AppGridLauncher(game) => self.app_grid_launcher(&game),
            Request::AppGridChanged { game, launcher } => self.app_grid_changed(&game, launcher),
            Request::GameData(game) => Ok(Response::GameData(cubby_core::ByteCount(
                self.game_data(&game)
                    .iter()
                    .map(|folder| cubby_install::tree_size(folder))
                    .sum(),
            ))),
            Request::Launch(game) => self.launch(&game),
            Request::LaunchWithoutSaves(game) => self.launch_with(
                &game,
                crate::launch::Launching {
                    without_saves: true,
                    ..Default::default()
                },
            ),
            Request::Stop(game) => self.stop(&game),
            Request::Runners => Ok(Response::Runners(self.runners())),
            Request::SetUpRunners => self.set_up_runners(),
            Request::OwnStatus(source) => Ok(crate::services::social(source)?.own_status(self)),
            Request::SetStatus { source, status } => {
                crate::services::social(source)?.set_status(self, status)
            }
            Request::SaveStatus(game) => self.save_status(&game),
            Request::InstallOptions(game) => self.install_options(&game),
            Request::InstallSizes(game, platform) => self.install_sizes(&game, platform),
            Request::Wishlist(source) => match crate::services::find(source) {
                Ok(service) => service.wishlist(self),
                Err(_) => Ok(Response::Wishlist(None)),
            },
            Request::Compatibility(game) => match crate::services::find(game.source()) {
                Ok(service) => service.compatibility(self, &game),
                Err(_) => Ok(Response::Compatibility(cubby_proto::Compatibility {
                    protondb: None,
                })),
            },
            Request::Branches(game) => match crate::services::find(game.source()) {
                Ok(service) => service.branches(self, &game),
                Err(_) => Ok(Response::Branches(None)),
            },
            Request::ChooseBranch { game, branch } => {
                crate::services::find(game.source())?.choose_branch(self, &game, &branch)
            }
            Request::SetNickname { person, nickname } => {
                crate::services::social(person.source)?.set_nickname(self, &person.id, &nickname)
            }
            Request::SetBlocked { person, block } => {
                crate::services::social(person.source)?.set_blocked(self, &person.id, block)
            }
            Request::JoinGame(person) => {
                crate::services::social(person.source)?.join(self, &person.id)
            }
            Request::ChooseLanguage { game, language } => {
                crate::services::find(game.source())?.choose_language(self, &game, &language)
            }
            Request::UnlockBranches { game, code } => {
                crate::services::find(game.source())?.unlock_branches(self, &game, &code)
            }
            Request::Conversations(source) => self
                .kept_answer(&CONVERSATIONS, source)
                .map(Response::Conversations),
            Request::LeaveChat(chat) => {
                let left = crate::services::social(chat.source())?.leave_chat(self, &chat)?;
                self.conversations.update(self, &chat.source(), |list| {
                    list.retain(|conversation| conversation.chat != chat);
                });
                Ok(left)
            }
            // Read as it's answered: the fresh look in the background marks
            // it read with the service.
            Request::Messages(chat) => self.kept_answer(&MESSAGES, chat).map(Response::Messages),
            Request::SendMessage { chat, text } => {
                crate::services::social(chat.source())?.send_message(self, &chat, &text)
            }
            Request::SyncSaves(game) => self.sync_saves_now(&game),
            Request::RestoreBackup { game, backup } => self.restore_backup(&game, &backup),
            Request::DismissSaveNotice(game) => self.dismiss_save_notice(&game),
            Request::LocalSaves(game) => self.local_saves(&game),
            Request::BackUpSaves(game) => self.back_up_saves(&game),
            Request::SetSavesFolder { game, folder } => self.set_saves_folder(&game, folder),
            Request::Achievements(game) => self
                .kept_answer(&ACHIEVEMENTS, game)
                .map(Response::Achievements),
            Request::Friends(source) => crate::services::social(source)?.friends(self),
            Request::Profile(person) => self.kept_answer(&PROFILES, person).map(Response::Profile),
            Request::CompareAchievements {
                person,
                achievement_set,
            } => self
                .kept_answer(&COMPARED, (person, achievement_set))
                .map(Response::Compared),
            Request::Befriend(person) => {
                crate::services::social(person.source)?.befriend(self, &person.id)
            }
            Request::Unfriend(person) => {
                crate::services::social(person.source)?.unfriend(self, &person.id)
            }
            Request::AddFriend { source, name } => {
                crate::services::social(source)?.add_friend(self, &name)
            }
            Request::WebSignIn(source) => crate::services::shop(source)?.web_sign_in(self),
            Request::ShopLink { source, url } => Ok(Response::ShopLink(
                crate::services::shop(source)?.shop_link(&url),
            )),
        }
    }

    fn import(
        &self,
        title: String,
        executable: &Path,
        platform: cubby_core::Platform,
    ) -> Result<Response, Error> {
        if !executable.is_absolute() {
            return Err(Error::new(
                ErrorKind::Invalid,
                "the program must be given as an absolute path",
            ));
        }
        let folder = executable.parent().unwrap_or(executable).to_owned();
        self.add_local(title, folder, platform, Artwork::default(), |entry| {
            entry.executable = Some(executable.to_owned());
        })
    }

    /// The Flatpak games installed, each marked if the library has it.
    fn flatpaks(&self) -> Vec<cubby_proto::Flatpak> {
        let found = crate::flatpaks::games(&crate::flatpaks::installations());
        let library = self.library();
        let added: Vec<String> = library
            .entries()
            .filter_map(|entry| entry.flatpak.clone())
            .collect();
        found
            .into_iter()
            .map(|game| cubby_proto::Flatpak {
                added: added.contains(&game.app),
                app: game.app,
                name: game.name,
                icon: game.icon,
            })
            .collect()
    }

    fn add_flatpak(&self, app: &str) -> Result<Response, Error> {
        let found = crate::flatpaks::find(&crate::flatpaks::installations(), app)
            .ok_or_else(|| Error::new(ErrorKind::Invalid, "that Flatpak isn't installed"))?;
        if let Some(entry) = self
            .library()
            .entries()
            .find(|entry| entry.flatpak.as_deref() == Some(app))
        {
            return Ok(Response::Imported(entry.game.id.clone()));
        }
        let art = Artwork {
            icon: found.icon.clone(),
            ..Artwork::default()
        };
        let app = found.app.clone();
        self.add_local(
            found.name,
            found.folder,
            cubby_core::Platform::Linux,
            art,
            |entry| {
                entry.flatpak = Some(app);
            },
        )
    }

    /// Adds a game of the user's own (a program, a Flatpak), installed in
    /// `folder`; `finish` fills in how it starts.
    fn add_local(
        &self,
        title: String,
        folder: std::path::PathBuf,
        platform: cubby_core::Platform,
        art: Artwork,
        finish: impl FnOnce(&mut Entry),
    ) -> Result<Response, Error> {
        let title = title.trim().to_owned();
        if title.is_empty() {
            return Err(Error::new(ErrorKind::Invalid, "the game needs a title"));
        }
        let mut library = self.library();
        let id = unused_id(&library, &title);
        let game = Game {
            id: id.clone(),
            title,
            platforms: vec![platform],
            art,
            install: InstallState::Installed(Installation {
                path: folder,
                platform,
                version: String::new(),
                size: ByteCount::ZERO,
                options: Vec::new(),
                tags: None,
                update: None,
            }),
            playtime: Playtime::default(),
            favourite: false,
            description: None,
            store_page: None,
            extras: Default::default(),
            app_grid: Default::default(),
        };
        let mut entry = Entry {
            game: game.clone(),
            executable: None,
            settings: None,
            services: Default::default(),
            saves_folder: None,
            flatpak: None,
            window_program: None,
            window_app_id: None,
            launcher: None,
        };
        finish(&mut entry);
        library.insert(entry).map_err(io_error)?;
        drop(library);
        self.publish(Event::GameChanged(Box::new(game)));
        self.find_local_art_soon(id.clone());
        Ok(Response::Imported(id))
    }

    fn forget(&self, game: &GameId) -> Result<Response, Error> {
        if game.source() != Source::Imported {
            return Err(Error::new(
                ErrorKind::Invalid,
                "only imported games can be removed from the library",
            ));
        }
        let removed = self.library().remove(game).ok_or_else(|| unknown(game))?;
        removed.map_err(io_error)?;
        self.publish(Event::GameRemoved(game.clone()));
        Ok(Response::Done)
    }

    /// Applies `change` to a game, saves, and tells subscribers.
    fn change(&self, game: &GameId, change: impl FnOnce(&mut Entry)) -> Result<(), Error> {
        let mut library = self.library();
        library
            .update(game, change)
            .ok_or_else(|| unknown(game))?
            .map_err(io_error)?;
        let changed = library.get(game).map(|entry| entry.game.clone());
        drop(library);
        if let Some(changed) = changed {
            self.publish(Event::GameChanged(Box::new(changed)));
        }
        Ok(())
    }

    /// Changes any number of games with `change`, saving once.
    pub(crate) fn edit_library<T>(
        &self,
        change: impl FnOnce(&mut std::collections::BTreeMap<GameId, Entry>) -> T,
    ) -> Result<T, Error> {
        self.library().edit(change).map_err(io_error)
    }

    pub(crate) fn publish(&self, event: Event) {
        // A message that came: in the conversation's kept messages, and as
        // its last, so a kept answer given later isn't behind the window.
        if let Event::Message { chat, message } = &event {
            self.messages.update(self, chat, |messages| {
                if !messages.iter().rev().take(5).any(|known| known == message) {
                    messages.push(message.clone());
                }
            });
            self.conversations.update(self, &chat.source(), |list| {
                if let Some(conversation) = list.iter_mut().find(|known| &known.chat == chat) {
                    conversation.last = Some(message.clone());
                    conversation.at = message.at;
                }
            });
        }
        // A game that can no longer start loses its launcher in the app grid.
        match &event {
            Event::GameRemoved(game) => self.drop_launcher(game, true),
            Event::GameChanged(game)
                if game.app_grid != cubby_core::AppGrid::Absent
                    && game.install.installation().is_none() =>
            {
                self.drop_launcher(&game.id, false);
            }
            _ => {}
        }
        {
            let mut playing = lock(&self.playing);
            match &event {
                Event::GameStarted(game) => {
                    playing.insert(game.clone(), std::time::Instant::now());
                }
                Event::GameExited { game, .. } => {
                    playing.remove(game);
                }
                _ => {}
            }
        }
        // No subscribers is fine: nobody is watching.
        let _ = self.events.send(event);
    }

    pub(crate) fn preferences(&self) -> MutexGuard<'_, StoredPreferences> {
        lock(&self.preferences)
    }

    pub(crate) fn jobs(&self) -> MutexGuard<'_, Jobs> {
        // As for the library: changes roll back on failure.
        lock(&self.jobs)
    }

    pub(crate) fn library(&self) -> MutexGuard<'_, Library> {
        // A panic while holding the lock can't leave the library half-changed
        // (changes roll back on failure), so a poisoned lock is still usable.
        lock(&self.library)
    }
}

/// An identifier for an imported game: its title in lowercase with dashes
/// ("Night Orchard" becomes `imported:night-orchard`), numbered if taken.
fn unused_id(library: &Library, title: &str) -> GameId {
    let mut slug = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = match slug.trim_end_matches('-') {
        "" => "game",
        slug => slug,
    };
    (1..)
        .map(|n| match n {
            1 => slug.to_owned(),
            n => format!("{slug}-{n}"),
        })
        .filter_map(|key| GameId::new(Source::Imported, key).ok())
        .find(|id| !library.contains(id))
        .unwrap_or_else(|| unreachable!("a free identifier always exists"))
}

pub(crate) fn unknown(game: &GameId) -> Error {
    Error::new(
        ErrorKind::UnknownGame,
        format!("no game {game} in the library"),
    )
}

fn io_error(err: std::io::Error) -> Error {
    Error::new(ErrorKind::Io, format!("couldn't save the library: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubby_core::Platform;

    fn import(service: &Service, title: &str) -> GameId {
        match service.handle(Request::Import {
            title: title.into(),
            executable: "/games/orchard/run.sh".into(),
            platform: Platform::Linux,
        }) {
            Ok(Response::Imported(id)) => id,
            other => panic!("import failed: {other:?}"),
        }
    }

    #[test]
    fn stopping_a_game_that_is_starting_ends_its_start() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        let game = import(&service, "Night Orchard");
        // Neither starting nor running: nothing to stop.
        assert!(service.stop(&game).is_err());
        crate::util::lock(&service.starting).insert(game.clone());
        assert!(matches!(service.stop(&game), Ok(Response::Done)));
        assert!(service.start_stopped(&game));
    }

    #[test]
    fn imported_ids_are_readable_and_unique() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        assert_eq!(import(&service, "Night Orchard").key(), "night-orchard");
        assert_eq!(import(&service, "Night Orchard").key(), "night-orchard-2");
        assert_eq!(import(&service, " ?! ").key(), "game");
    }

    /// Nothing to do: no window, nothing playing or queued, and no game
    /// that updates on its own. Each of those keeps it.
    #[test]
    fn the_service_is_idle_only_with_nothing_to_do() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        assert!(service.idle());
        let window = service.subscribe();
        assert!(!service.idle(), "a window watching");
        drop(window);
        let game = GameId::new(Source::Epic, "Game").unwrap();
        lock(&service.starting).insert(game.clone());
        assert!(!service.idle(), "a game starting");
        lock(&service.starting).remove(&game);
        assert!(service.idle());

        // An imported game has no updates to watch for.
        let id = import(&service, "Saltwind");
        assert!(service.idle());
        service
            .jobs()
            .add(cubby_core::JobKind::Verify { game: id.clone() })
            .unwrap();
        assert!(!service.idle(), "a job waiting");
    }

    /// A restart asked for while a game starts waits for it; with nothing
    /// running it says so to windows, once, and the service makes way.
    #[test]
    fn a_restart_waits_for_play() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        let mut events = service.subscribe();
        let game = GameId::new(Source::Epic, "Game").unwrap();
        lock(&service.starting).insert(game.clone());
        service.handle(Request::Restart).unwrap();
        assert!(events.try_recv().is_err(), "waits while it starts");
        lock(&service.starting).remove(&game);
        service.restart_if_asked();
        assert!(matches!(events.try_recv(), Ok(Event::Restarting)));
        service.restart_if_asked();
        assert!(events.try_recv().is_err(), "once");
    }

    #[test]
    fn changes_are_published() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        let mut events = service.subscribe();
        let id = import(&service, "Saltwind");
        service
            .handle(Request::SetFavourite {
                game: id.clone(),
                favourite: true,
            })
            .unwrap();
        assert!(matches!(events.try_recv(), Ok(Event::GameChanged(game)) if !game.favourite));
        assert!(matches!(events.try_recv(), Ok(Event::GameChanged(game)) if game.favourite));
    }

    #[test]
    fn rejects_bad_imports() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        for (title, executable) in [("", "/a"), ("Ok", "relative/path")] {
            let err = service
                .handle(Request::Import {
                    title: title.into(),
                    executable: executable.into(),
                    platform: Platform::Linux,
                })
                .unwrap_err();
            assert_eq!(err.kind, ErrorKind::Invalid);
        }
    }

    #[test]
    fn only_imported_games_can_be_forgotten() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        let epic = GameId::new(Source::Epic, "x").unwrap();
        assert_eq!(
            service.handle(Request::Forget(epic)).unwrap_err().kind,
            ErrorKind::Invalid
        );
        let id = import(&service, "Saltwind");
        service.handle(Request::Forget(id.clone())).unwrap();
        assert_eq!(
            service.handle(Request::Settings(id)).unwrap_err().kind,
            ErrorKind::UnknownGame
        );
    }
}

#[cfg(test)]
mod playing_tests {
    use super::*;

    #[test]
    fn a_window_opening_mid_game_hears_its_playing() {
        let service = Service::new(
            Library::in_memory(),
            Jobs::in_memory(),
            StoredPreferences::in_memory(),
        );
        let game: GameId = "epic:alpha".parse().unwrap();
        let playing = |service: &Service| match service.handle(Request::Playing) {
            Ok(Response::Playing(playing)) => playing,
            other => panic!("{other:?}"),
        };
        assert!(playing(&service).is_empty());
        service.publish(Event::GameStarted(game.clone()));
        let now = playing(&service);
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].0, game);
        service.publish(Event::GameExited {
            game,
            played: std::time::Duration::from_secs(60),
            note: None,
        });
        assert!(playing(&service).is_empty(), "it ended");
    }
}

/// A game's achievements, asked of its service.
static ACHIEVEMENTS: crate::kept::Asking<GameId, Option<cubby_proto::Achievements>> =
    crate::kept::Asking {
        kept: |service| &service.achievements,
        ask: |service, game, pictures| {
            let Ok(store) = crate::services::find(game.source()) else {
                return Ok(None);
            };
            match store.achievements(service, game, pictures)? {
                Response::Achievements(achievements) => Ok(achievements),
                other => Err(unexpected(other)),
            }
        },
        changed: |game, achievements| Event::AchievementsChanged { game, achievements },
    };

/// A game's achievements beside someone's, asked of their service.
static COMPARED: crate::kept::Asking<(cubby_proto::Person, String), cubby_proto::Compared> =
    crate::kept::Asking {
        kept: |service| &service.compared,
        ask: |service, (person, set), pictures| match crate::services::social(person.source)?
            .compare_achievements(service, &person.id, set, pictures)?
        {
            Response::Compared(compared) => Ok(compared),
            other => Err(unexpected(other)),
        },
        changed: |(person, achievement_set), compared| Event::ComparedChanged {
            person,
            achievement_set,
            compared,
        },
    };

/// Someone's profile, asked of their service.
static PROFILES: crate::kept::Asking<cubby_proto::Person, cubby_proto::FriendProfile> =
    crate::kept::Asking {
        kept: |service| &service.profiles,
        ask: |service, person, _| match crate::services::social(person.source)?
            .profile(service, &person.id)?
        {
            Response::Profile(profile) => Ok(profile),
            other => Err(unexpected(other)),
        },
        changed: |person, profile| Event::ProfileChanged { person, profile },
    };

/// A service's conversations, asked of it.
static CONVERSATIONS: crate::kept::Asking<Source, Vec<cubby_proto::Conversation>> =
    crate::kept::Asking {
        kept: |service| &service.conversations,
        ask: |service, source, _| match crate::services::social(*source)?.conversations(service)? {
            Response::Conversations(list) => Ok(list),
            other => Err(unexpected(other)),
        },
        changed: |source, conversations| Event::ConversationsChanged {
            source,
            conversations,
        },
    };

/// A conversation's messages, asked of its service, which counts them read.
static MESSAGES: crate::kept::Asking<cubby_proto::Chat, Vec<cubby_proto::ChatMessage>> =
    crate::kept::Asking {
        kept: |service| &service.messages,
        ask: |service, chat, _| match crate::services::social(chat.source())?
            .messages(service, chat)?
        {
            Response::Messages(messages) => Ok(messages),
            other => Err(unexpected(other)),
        },
        changed: |chat, messages| Event::MessagesChanged { chat, messages },
    };

impl crate::kept::Answer for cubby_proto::FriendProfile {}

impl crate::kept::Answer for Vec<cubby_proto::ChatMessage> {}

impl crate::kept::Answer for Vec<cubby_proto::Conversation> {
    // Read in a window since, a kept count would be stale; the fresh look
    // brings the counts that stand.
    fn to_keep(&self) -> Self {
        self.iter()
            .cloned()
            .map(|conversation| cubby_proto::Conversation {
                unread: 0,
                ..conversation
            })
            .collect()
    }
}

/// A service's answer of the wrong kind.
fn unexpected(answer: Response) -> Error {
    Error::new(
        ErrorKind::Internal,
        format!("the service answered {answer:?}"),
    )
}

impl crate::kept::Answer for Option<cubby_proto::Achievements> {
    fn lacks(&self, kept: &Self) -> bool {
        matches!((self, kept), (Some(fresh), Some(kept)) if !fresh.progress_known && kept.progress_known)
    }
}

impl crate::kept::Answer for cubby_proto::Compared {
    fn lacks(&self, kept: &Self) -> bool {
        (!self.theirs_known && kept.theirs_known) || (!self.yours_known && kept.yours_known)
    }
}
