//! The game services (decision 0018): one module per service, each behind
//! [`GameService`], listed in [`all`]. Nothing outside a service's own
//! module names it; the rest of the daemon finds a game's service by its
//! source ([`find`]) and asks it.
//!
//! Adding a service: a module implementing [`GameService`] (and
//! [`Social`] or [`ShopSite`] if it has them), and a line in [`all`].
//! Removing one: the reverse.

#[cfg(feature = "epic")]
pub(crate) mod epic;
#[cfg(feature = "steam")]
pub(crate) mod steam;

use crate::Service;
use skiff_core::{GameId, SaveFile, SaveRules, Source};
use skiff_proto::{Error, ErrorKind, Response, ServiceInfo, ShopAction, Status};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// What each service keeps while the daemon runs: its account and
/// connections. One field per service, as in [`all`].
#[derive(Debug, Default)]
pub struct States {
    #[cfg(feature = "epic")]
    pub(crate) epic: epic::State,
    #[cfg(feature = "steam")]
    pub(crate) steam: steam::State,
}

impl States {
    /// Every service's saved state, from the data folder `data`. Blocks
    /// (on the system keyring, for one): call it off async threads.
    #[cfg_attr(not(any(feature = "epic", feature = "steam")), allow(unused_variables))]
    pub fn open(folders: &crate::Folders) -> std::io::Result<States> {
        Ok(States {
            #[cfg(feature = "epic")]
            epic: epic::State::open(folders)?,
            #[cfg(feature = "steam")]
            steam: steam::State::open(folders)?,
        })
    }
}

/// Starts every service's own work (syncing its library, its chat) on
/// threads of their own.
pub fn start(service: std::sync::Arc<Service>) {
    for game_service in all() {
        game_service.start(service.clone());
    }
}

/// What the library keeps of a game for its service, beside the game
/// itself: one optional field per service, flattened into the entry under
/// the service's key.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Records {
    #[cfg(feature = "epic")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) epic: Option<epic::record::EpicItem>,
}

/// Why a store is signed out when its sign-in can't be read at start.
#[cfg_attr(not(any(feature = "epic", feature = "steam")), allow(dead_code))]
pub(crate) const KEYRING_FAILED: &str = "Skiff couldn't read your sign-in from the system keyring";

/// A source of games: its account, and what it can do.
pub(crate) trait GameService: Sync {
    /// Starts its own work, once the daemon is up.
    fn start(&self, _service: std::sync::Arc<Service>) {}
    /// Brings its games in the library up to date now (`Request::Refresh`).
    fn refresh(&self, _service: &Service) {}
    /// Finds out now which installed games have updates, marking them and
    /// queueing those that update on their own (`Request::CheckUpdates`).
    /// Returns once it knows; a store not signed in has nothing to check.
    fn check_updates(&self, _service: &Service) -> Result<(), Error> {
        Ok(())
    }
    /// Its games' source.
    fn source(&self) -> Source;
    /// What the window shows of it.
    fn info(&self) -> ServiceInfo;
    /// Its account, as the window shows it (`Request::Account`).
    fn account(&self, service: &Service) -> skiff_proto::AccountState;
    /// Shows its own client, which its games run beside, to be signed in
    /// to (`Request::SignInClient`).
    fn sign_in_client(&self, _service: &Service) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "this store has no client of its own here",
        ))
    }
    /// Where the user signs in, in the store's browser (`Request::SignInUrl`).
    fn sign_in_url(&self, service: &Service) -> Result<Response, Error>;
    /// Finishes signing in with the code the page gave (`Request::SignIn`).
    fn sign_in(&self, service: &Service, code: &str) -> Result<Response, Error>;
    /// Signs out and forgets the session (`Request::SignOut`).
    fn sign_out(&self, service: &Service) -> Result<Response, Error>;
    /// Begins signing in in the window (`Request::BeginSignIn`), for a
    /// service that signs in so (`SignInWay::PasswordOrQr`).
    fn begin_sign_in(
        &self,
        _service: &Service,
        _with: skiff_proto::SignInWith,
    ) -> Result<Response, Error> {
        Err(not_this_way())
    }
    /// The code a sign-in asked for (`Request::SignInCode`).
    fn sign_in_code(&self, _service: &Service, _code: &str) -> Result<Response, Error> {
        Err(not_this_way())
    }
    /// Gives up a sign-in under way (`Request::CancelSignIn`).
    fn cancel_sign_in(&self, _service: &Service) -> Result<Response, Error> {
        Ok(Response::Done)
    }
    /// Whether `game` can be started; why not, if it can't.
    fn check_launch(&self, _service: &Service, _game: &GameId) -> Result<(), Error> {
        Ok(())
    }
    /// A prefix already belonging to an externally installed Windows game.
    /// Stores may provide it so direct launches preserve that installation's
    /// saves, configuration and redistributables.
    fn launch_prefix(&self, _service: &Service, _game: &GameId) -> Option<PathBuf> {
        None
    }
    /// A Proton build already selected for an externally installed game.
    /// Its folder is passed to umu so the store's prefix is not migrated by
    /// Skiff's otherwise independent default build.
    fn launch_proton(&self, _service: &Service, _game: &GameId) -> Option<PathBuf> {
        None
    }
    /// Whether `game` runs beside the store's own client (Steam's, hidden:
    /// decision 0023): `Some(true)` if the client must be started (or
    /// signed in to) first, `Some(false)` if it's ready, `None` if the game
    /// runs without it. Asked before a launch, to plan its steps.
    fn beside_client(&self, _service: &Service, _game: &GameId) -> Option<bool> {
        None
    }
    /// Readies the store's own client for `game`, where the game runs
    /// beside it (Steam's, hidden: decision 0023), telling the start card
    /// how it goes: the client's folder, for the game to be pointed at.
    fn ready_client(
        &self,
        _service: &Service,
        _game: &GameId,
        _report: &mut dyn FnMut(skiff_proto::StartStep),
    ) -> Result<Option<PathBuf>, Error> {
        Ok(None)
    }
    /// Whether a Windows game beside the store's client needs something of
    /// the client's installed before it starts (Valve's anti-cheat
    /// runtimes for Proton): to plan its steps.
    fn client_tools_due(&self, _service: &Service, _game: &GameId) -> bool {
        false
    }
    /// What a Windows game beside the store's client is started with from
    /// the client's tools (Valve's anti-cheat runtimes for Proton),
    /// installing or updating them first and telling the start card. Notes
    /// on any that couldn't be had, for the game's log: the game still
    /// starts without them.
    fn client_tools(
        &self,
        _service: &Service,
        _game: &GameId,
        _report: &mut dyn FnMut(skiff_proto::StartStep),
        _notes: &mut Vec<String>,
    ) -> Vec<(String, String)> {
        Vec::new()
    }
    /// A store-configured shell launch template (`%command%` marks the
    /// complete launch), preserved for externally installed games.
    fn launch_template(&self, _service: &Service, _game: &GameId) -> Option<String> {
        None
    }
    /// umu-launcher's name for the service ("egs"), by which it finds a
    /// game's Proton fixes.
    fn umu_store(&self) -> &'static str;
    /// What a game of the service's is started with besides its program:
    /// its arguments (a session for the game to sign in with), and notes on
    /// anything that couldn't be had, for the game's log. `windows`: it runs
    /// through Proton.
    fn launch_arguments(
        &self,
        service: &Service,
        game: &GameId,
        windows: bool,
    ) -> (Vec<String>, Vec<String>);
    /// One of its games exited: what it made for the game to start with
    /// (a token, say) can go.
    fn game_exited(&self, _service: &Service, _game: &GameId) {}
    /// What must run in a Windows game's prefix before it first starts
    /// there: its redistributables' installers (Visual C++, DirectX), as
    /// the service's own app would run them. `folder`: where it's
    /// installed.
    fn install_scripts(
        &self,
        _service: &Service,
        _game: &GameId,
        _folder: &std::path::Path,
    ) -> Result<Vec<ScriptRun>, Error> {
        Ok(Vec::new())
    }
    /// umu-launcher's id for a game, if the service knows it (Steam's are
    /// `umu-APPID`); else umu's database is asked by [`Self::umu_store`].
    fn umu_id(&self, _game: &GameId) -> Option<String> {
        None
    }
    /// A game's achievements and the account's progress
    /// (`Request::Achievements`); `None` if it has none.
    fn achievements(
        &self,
        _service: &Service,
        _game: &GameId,
        _pictures: crate::kept::Pictures,
    ) -> Result<Response, Error> {
        Ok(Response::Achievements(None))
    }
    /// The account's wishlist (`Request::Wishlist`); `None` where the
    /// service keeps none Skiff can read.
    fn wishlist(&self, _service: &Service) -> Result<Response, Error> {
        Ok(Response::Wishlist(None))
    }
    /// How a game is rated for Linux (`Request::Compatibility`).
    fn compatibility(&self, _service: &Service, _game: &GameId) -> Result<Response, Error> {
        Ok(Response::Compatibility(skiff_proto::Compatibility {
            protondb: None,
        }))
    }
    /// A game's branches (`Request::Branches`); `None` where it has none
    /// to choose.
    fn branches(&self, _service: &Service, _game: &GameId) -> Result<Response, Error> {
        Ok(Response::Branches(None))
    }
    /// Installs a game from a branch from now on (`Request::ChooseBranch`).
    fn choose_branch(
        &self,
        _service: &Service,
        _game: &GameId,
        _branch: &str,
    ) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "its games have no branches to choose",
        ))
    }
    /// Installs a game's files in a language from now on
    /// (`Request::ChooseLanguage`).
    fn choose_language(
        &self,
        _service: &Service,
        _game: &GameId,
        _language: &str,
    ) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "its games have no languages to choose",
        ))
    }
    /// A beta code for a game (`Request::UnlockBranches`).
    fn unlock_branches(
        &self,
        _service: &Service,
        _game: &GameId,
        _code: &str,
    ) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "its games have no beta codes",
        ))
    }
    /// The user's preferences changed: which parts of it they want may
    /// have (Integrations).
    fn preferences_changed(&self, _service: &Service) {}
    /// How its games install, if Skiff installs them.
    fn installs(&self) -> Option<&dyn Installs> {
        None
    }
    /// Its cloud saves, if it keeps games' saves.
    fn cloud_saves(&self) -> Option<&dyn CloudSaves> {
        None
    }
    /// Its friends, profiles and status, if it has them.
    fn social(&self) -> Option<&dyn Social> {
        None
    }
    /// Its shop's site, if it has one.
    fn shop(&self) -> Option<&dyn ShopSite> {
        None
    }
}

/// One program an install script runs in a game's prefix, once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptRun {
    /// What marks it done: the key the script says it leaves, else its
    /// program.
    pub(crate) key: String,
    /// The program, on this computer.
    pub(crate) program: PathBuf,
    /// Its arguments.
    pub(crate) arguments: Vec<String>,
}

fn not_this_way() -> Error {
    Error::new(ErrorKind::Unsupported, "it doesn't sign in that way")
}

/// A build's files, as its service lists them: the install engine's plan
/// of every file, each file's install tags (in the plan's order), the
/// build's version, and the program to start, relative to the install
/// folder, if it names one.
pub(crate) struct BuildFiles {
    pub(crate) version: String,
    pub(crate) plan: skiff_install::Plan,
    pub(crate) tags: Vec<Vec<String>>,
    pub(crate) launch: Option<String>,
}

impl BuildFiles {
    /// The plan of the files installed for install `tags` (`None`: every
    /// file). A file with no tags goes with the empty tag, else with any
    /// of its own.
    pub(crate) fn chosen(&self, tags: Option<&BTreeSet<String>>) -> skiff_install::Plan {
        let Some(tags) = tags else {
            return self.plan.clone();
        };
        let wanted: std::collections::HashSet<&str> = self
            .plan
            .files
            .iter()
            .zip(&self.tags)
            .filter(|(_, file_tags)| {
                if file_tags.is_empty() {
                    tags.contains("")
                } else {
                    file_tags.iter().any(|tag| tags.contains(tag))
                }
            })
            .map(|(file, _)| file.path.as_str())
            .collect();
        self.plan.only(|file| wanted.contains(file.path.as_str()))
    }
}

/// A build to install, from its service: its files, where its chunks come
/// from, the record to keep for later (verifying, updating, removing),
/// and what the service needs of it again (`handle`, its own).
pub(crate) struct Build {
    pub(crate) files: BuildFiles,
    pub(crate) chunks: Box<dyn skiff_install::Source + Send>,
    pub(crate) record: Vec<u8>,
    // Only Epic's builds keep one yet.
    #[cfg_attr(not(feature = "epic"), allow(dead_code))]
    pub(crate) handle: Box<dyn std::any::Any + Send + Sync>,
}

/// What installing a build takes, as its service measured it: its
/// required parts, and each optional part (and DLC) besides.
pub(crate) struct InstallSizes {
    pub(crate) download: u64,
    pub(crate) size: u64,
    pub(crate) parts: Vec<skiff_proto::OptionalPart>,
}

/// A service's side of installing: its builds and how they're kept. Running
/// the queue, writing, checking and removing files are the daemon's
/// (`installs.rs`, with `skiff-install`). An add-on with files of its own
/// (a DLC) is a build of its own, installed into its game's folder.
pub(crate) trait Installs: Sync {
    /// The current build of `game`, or of its add-on `add_on`, for
    /// `platform` (its Windows build through Proton, or its Linux one).
    /// Asks the service.
    fn build(
        &self,
        service: &Service,
        game: &GameId,
        add_on: Option<&str>,
        platform: skiff_core::Platform,
    ) -> Result<Build, Error>;
    /// A kept build record, read back.
    fn read_record(&self, record: &[u8]) -> Result<BuildFiles, String>;
    /// Where the record of an installed `game` (or of its add-on
    /// `add_on`) is kept.
    fn record_file(
        &self,
        service: &Service,
        game: &GameId,
        add_on: Option<&str>,
    ) -> Option<PathBuf>;
    /// The install tags for the chosen `options` of `build`; `None` if it
    /// has no optional parts (it installs whole).
    fn chosen_tags(
        &self,
        build: &Build,
        options: &[String],
    ) -> Result<Option<BTreeSet<String>>, Error>;
    /// What installing `game` takes, measured from its current build, and
    /// kept so it's measured once a build (`Request::InstallSizes`).
    fn install_sizes(
        &self,
        service: &Service,
        game: &GameId,
        platform: skiff_core::Platform,
    ) -> Result<InstallSizes, Error>;
    /// What installing `game` takes, if measured before.
    fn known_sizes(
        &self,
        service: &Service,
        game: &GameId,
        platform: skiff_core::Platform,
    ) -> Option<InstallSizes>;
}

/// How a source's games install, or why Skiff doesn't install them.
pub(crate) fn installs(source: Source) -> Result<&'static dyn Installs, Error> {
    find(source)?.installs().ok_or_else(|| {
        Error::new(
            ErrorKind::Unsupported,
            format!("Skiff doesn't install {} games", source.key()),
        )
    })
}

/// One save in a service's cloud: its name, unique and sorting by time,
/// and when it was made, in Unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CloudSave {
    pub(crate) name: String,
    pub(crate) made: u64,
}

/// A service's side of cloud saves: where a game keeps them, and the
/// saves in its cloud. Deciding which side is newer, backing up and
/// writing are the daemon's own (`saves.rs`); nothing in the cloud is
/// ever deleted.
pub(crate) trait CloudSaves: Sync {
    /// Where `game` keeps its saves and which files are saves; `None` if
    /// the service keeps none for it. May ask the service.
    fn rules(&self, service: &Service, game: &GameId) -> Result<Option<SaveRules>, String>;
    /// A save-folder variable that stands for the account, and the
    /// account's value for it (Epic's `{EpicId}`), if the service has one.
    fn account_variable(&self, service: &Service) -> Result<Option<(String, String)>, String>;
    /// The cloud's saves for `game`, oldest first.
    fn saves(&self, service: &Service, game: &GameId) -> Result<Vec<CloudSave>, String>;
    /// The files of one of them.
    fn download(
        &self,
        service: &Service,
        game: &GameId,
        save: &CloudSave,
    ) -> Result<Vec<SaveFile>, String>;
    /// Sends `files` up as a new save made at `made`; its name.
    fn upload(
        &self,
        service: &Service,
        game: &GameId,
        rules: &SaveRules,
        files: &[SaveFile],
        made: u64,
    ) -> Result<String, String>;
    /// Whether the cloud holds just what `files`, the saves here, do;
    /// `None` if the service can't say without fetching them.
    fn holds(
        &self,
        _service: &Service,
        _game: &GameId,
        _files: &[SaveFile],
    ) -> Result<Option<bool>, String> {
        Ok(None)
    }
    /// Whether the store's own client sends `game`'s saves up as it exits,
    /// so Skiff doesn't too (Steam's, hidden: decision 0023). Skiff still
    /// brings them down before it starts.
    fn client_uploads(&self, _service: &Service, _game: &GameId) -> bool {
        false
    }
    /// Whether, where [`Self::client_uploads`], the client has finished
    /// sending `game`'s saves up as it exited (or found none to send).
    fn client_synced_on_exit(&self, _service: &Service, _game: &GameId) -> bool {
        false
    }
    /// Before `game` starts beside its store's own client (in `client`, its
    /// folder; `prefix`, its Wine prefix): brings down the saves the save
    /// engine doesn't (other save folders, those kept through the client),
    /// which the client brings down only for games it starts itself. What
    /// happened, for the game's log.
    fn bring_down_for_client(
        &self,
        _service: &Service,
        _game: &GameId,
        _client: &std::path::Path,
        _prefix: &std::path::Path,
    ) -> Result<String, String> {
        Ok(String::new())
    }
}

/// A game's service's cloud saves, if it keeps them.
pub(crate) fn cloud_saves(source: Source) -> Option<&'static dyn CloudSaves> {
    find(source).ok()?.cloud_saves()
}

/// A service's people: friends, requests, profiles, and the user's status.
/// Accounts are the service's own identifiers.
pub(crate) trait Social: Sync {
    /// The friends and requests (`Request::Friends`).
    fn friends(&self, service: &Service) -> Result<Response, Error>;
    /// Someone's profile (`Request::Profile`).
    fn profile(&self, service: &Service, account: &str) -> Result<Response, Error>;
    /// The user's status (`Request::OwnStatus`).
    fn own_status(&self, service: &Service) -> Response;
    /// Shows the user as `status` (`Request::SetStatus`).
    fn set_status(&self, service: &Service, status: Status) -> Result<Response, Error>;
    /// A game's achievements, theirs beside the user's
    /// (`Request::CompareAchievements`).
    fn compare_achievements(
        &self,
        service: &Service,
        account: &str,
        achievement_set: &str,
        pictures: crate::kept::Pictures,
    ) -> Result<Response, Error>;
    /// Accepts or sends a request (`Request::Befriend`).
    fn befriend(&self, service: &Service, account: &str) -> Result<Response, Error>;
    /// Removes a friend, or declines or cancels a request
    /// (`Request::Unfriend`).
    fn unfriend(&self, service: &Service, account: &str) -> Result<Response, Error>;
    /// Sends a request by display name (`Request::AddFriend`).
    fn add_friend(&self, service: &Service, name: &str) -> Result<Response, Error>;
    /// The recent conversations (`Request::Conversations`).
    fn conversations(&self, _service: &Service) -> Result<Response, Error> {
        Ok(Response::Conversations(Vec::new()))
    }
    /// Gives someone a nickname (`Request::SetNickname`).
    fn set_nickname(
        &self,
        _service: &Service,
        _account: &str,
        _nickname: &str,
    ) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "nicknames can't be set on this service from Skiff",
        ))
    }
    /// Blocks or unblocks someone (`Request::SetBlocked`).
    fn set_blocked(
        &self,
        _service: &Service,
        _account: &str,
        _block: bool,
    ) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "people can't be blocked on this service from Skiff",
        ))
    }
    /// Joins a friend in their game (`Request::JoinGame`).
    fn join(&self, _service: &Service, _account: &str) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "joining friends isn't possible on this service",
        ))
    }
    /// Leaves a group chat (`Request::LeaveChat`).
    fn leave_chat(&self, _service: &Service, _chat: &skiff_proto::Chat) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "its group chats can't be left from Skiff",
        ))
    }
    /// The recent messages in a conversation (`Request::Messages`).
    fn messages(&self, _service: &Service, _chat: &skiff_proto::Chat) -> Result<Response, Error> {
        Ok(Response::Messages(Vec::new()))
    }
    /// Sends a message to a conversation (`Request::SendMessage`).
    fn send_message(
        &self,
        _service: &Service,
        _chat: &skiff_proto::Chat,
        _text: &str,
    ) -> Result<Response, Error> {
        Err(Error::new(
            ErrorKind::Unsupported,
            "messages aren't sent on this service yet",
        ))
    }
}

/// A service's shop site, shown in the window.
pub(crate) trait ShopSite: Sync {
    /// An address that opens the shop signed in (`Request::WebSignIn`).
    fn web_sign_in(&self, service: &Service) -> Result<Response, Error>;
    /// What a launcher link from the shop asks (`Request::ShopLink`).
    fn shop_link(&self, url: &str) -> Option<ShopAction>;
}

/// Every service this build has, in the sidebar's order.
pub(crate) fn all() -> &'static [&'static dyn GameService] {
    &[
        #[cfg(feature = "epic")]
        &epic::Epic,
        #[cfg(feature = "steam")]
        &steam::Steam,
    ]
}

/// The service a source's games come from.
pub(crate) fn find(source: Source) -> Result<&'static dyn GameService, Error> {
    all()
        .iter()
        .copied()
        .find(|service| service.source() == source)
        .ok_or_else(|| {
            Error::new(
                ErrorKind::Unsupported,
                format!("{} games have no service here", source.key()),
            )
        })
}

/// A service's people, or why there are none.
pub(crate) fn social(source: Source) -> Result<&'static dyn Social, Error> {
    find(source)?.social().ok_or_else(|| {
        Error::new(
            ErrorKind::Unsupported,
            format!("{} has no friends", source.key()),
        )
    })
}

/// A service's shop, or why there's none.
pub(crate) fn shop(source: Source) -> Result<&'static dyn ShopSite, Error> {
    find(source)?.shop().ok_or_else(|| {
        Error::new(
            ErrorKind::Unsupported,
            format!("{} has no shop", source.key()),
        )
    })
}
