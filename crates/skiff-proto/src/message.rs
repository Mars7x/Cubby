use crate::service::{Person, ServiceInfo, ShopAction};
use serde::{Deserialize, Serialize};
use skiff_core::{
    ByteCount, Game, GameId, GameSettings, Job, JobId, Platform, Preferences, Source, Tool,
    UnixTime,
};
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

/// Pairs a reply with its request. Chosen by the client, unique per
/// connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RequestId(pub u64);

/// Everything a client sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientMessage {
    /// Echoed in the daemon's reply.
    pub id: RequestId,
    /// What the client wants.
    pub request: Request,
}

/// Everything the daemon sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ServerMessage {
    /// The answer to one request.
    Reply {
        /// The request's identifier.
        id: RequestId,
        /// The answer, or why there isn't one.
        result: Result<Response, Error>,
    },
    /// Something changed. Only sent after [`Request::Subscribe`].
    Event(Event),
}

/// What a client can ask the daemon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// The first message on every connection. Answered with
    /// [`Response::Welcome`], or [`ErrorKind::VersionMismatch`] and a closed
    /// connection.
    Hello {
        /// The client's [`crate::PROTOCOL_VERSION`].
        protocol: u32,
        /// Who is connecting, for the daemon's log ("skiff 0.1.0").
        client: String,
    },
    /// Start receiving [`Event`]s.
    Subscribe,

    /// Every game in the library. Answered with [`Response::Library`].
    Library,
    /// Ask the stores for changes to the library now, instead of waiting for
    /// the daemon's next scheduled refresh.
    Refresh,
    /// Ask each store now whether the installed games have updates (the
    /// "Check for updates" button), instead of waiting for its hourly
    /// check. Answered with [`Response::Done`] once every store has
    /// answered, its updates already announced as games changed.
    CheckUpdates,
    /// Make way for a fresh Skiff, which sees what's been installed since
    /// this one's sandbox started (a Flatpak extension such as Gamescope):
    /// at once, or once no game is running or starting. The service says
    /// [`Event::Restarting`], then stops; the window starts Skiff again.
    Restart,
    /// Mark or unmark a favourite.
    SetFavourite {
        /// The game.
        game: GameId,
        /// Whether it is a favourite.
        favourite: bool,
    },
    /// Add a game by its executable. Answered with [`Response::Imported`].
    Import {
        /// The title to show.
        title: String,
        /// The program to run.
        executable: PathBuf,
        /// Which system the program is built for.
        platform: Platform,
    },
    /// The Flatpak games installed. Answered with [`Response::Flatpaks`].
    Flatpaks,
    /// Add an installed Flatpak game by its application id. Answered with
    /// [`Response::Imported`].
    AddFlatpak(String),
    /// Remove an imported game from the library. Its files stay.
    Forget(GameId),

    /// A game's launch settings. Answered with [`Response::Settings`].
    Settings(GameId),
    /// Replace a game's launch settings.
    SetSettings(GameId, GameSettings),

    /// Queue an install. Answered with [`Response::Queued`].
    Install {
        /// The game.
        game: GameId,
        /// The build to install.
        platform: Platform,
        /// The folder to install into.
        path: PathBuf,
        /// The optional parts to include, by the store's identifier
        /// ([`InstallOptions::parts`]).
        options: Vec<String>,
    },
    /// Queue a change to an installed game's add-ons: those in `options`
    /// installed, the rest it has removed. Answered with
    /// [`Response::Queued`].
    ChangeAddOns {
        /// The game.
        game: GameId,
        /// The add-ons it should have, by identifier.
        options: Vec<String>,
    },
    /// Queue an update. Answered with [`Response::Queued`].
    Update(GameId),
    /// Queue a check and repair of a game's files. Answered with
    /// [`Response::Queued`].
    Verify(GameId),
    /// Queue an uninstall; `with_data`, its data too (its Windows prefix,
    /// if Skiff's own, and its shader cache). Answered with
    /// [`Response::Queued`].
    Uninstall {
        /// The game.
        game: GameId,
        /// Its data goes too.
        with_data: bool,
    },
    /// How much of a game's data an uninstall can remove besides its files
    /// (its Windows prefix, if Skiff's own, and shader cache). Answered with
    /// [`Response::GameData`].
    GameData(GameId),
    /// What a game's launcher in the desktop's app grid holds, for the
    /// window to add it through the Dynamic Launcher portal (decision
    /// 0025). Answered with [`Response::AppGridLauncher`].
    AppGridLauncher(GameId),
    /// A game's launcher was added to the app grid, carrying `launcher` as
    /// its window name, or (`None`) removed.
    AppGridChanged {
        /// The game.
        game: GameId,
        /// The window name its launcher carries.
        launcher: Option<String>,
    },

    /// Every job the daemon knows. Answered with [`Response::Jobs`].
    Jobs,
    /// Pause a job; it keeps its place in the queue.
    Pause(JobId),
    /// Resume a paused job, or retry a failed one.
    Resume(JobId),
    /// Stop a job and discard its partial work.
    Cancel(JobId),
    /// Move a queued job to just before another, or to the end.
    Reorder {
        /// The job to move.
        job: JobId,
        /// The job it goes before; `None` for the end of the queue.
        before: Option<JobId>,
    },

    /// Start a game. Its start and exit arrive as events. If its cloud
    /// saves can't be brought down first, it isn't started: the answer is
    /// [`ErrorKind::SavesUnavailable`].
    Launch(GameId),
    /// Start a game though its cloud saves can't be brought down: from the
    /// saves on this computer (the player chose to).
    LaunchWithoutSaves(GameId),
    /// Stop a running game: asked to close, then ended if it hasn't after
    /// a few seconds. Its exit arrives as [`Event::GameExited`].
    Stop(GameId),
    /// Move an installed game into `to` (a drive's games folder). Answered
    /// with [`Response::Queued`].
    Move {
        /// The game.
        game: GameId,
        /// The folder its own goes into.
        to: PathBuf,
    },
    /// The games on the account's wishlist at a service, with what they
    /// cost now. Answered with [`Response::Wishlist`]; asks the store.
    Wishlist(Source),
    /// How a game is rated for running on Linux: ProtonDB's rating.
    /// Answered with [`Response::Compatibility`]; asks ProtonDB.
    Compatibility(GameId),
    /// Where a game could install: the drives, its sizes if they're known
    /// ([`Request::InstallSizes`]), and what's downloading now. Answered at
    /// once with [`Response::InstallOptions`], from what's on this computer.
    InstallOptions(GameId),
    /// What installing a game's build for a system takes, from its current
    /// manifest: answered with [`Response::InstallSizes`], and kept, so it's
    /// asked of the store once per build.
    InstallSizes(GameId, Platform),
    /// A game's branches (its public version and its betas) and which one
    /// it installs from. Answered with [`Response::Branches`]; asks the
    /// store.
    Branches(GameId),
    /// Install a game from `branch` from now on. Answered with
    /// [`Response::Queued`] for the update that moves it there, or
    /// [`Response::Done`] when it's on that branch already.
    ChooseBranch {
        /// The game.
        game: GameId,
        /// The branch, by [`Branch::name`].
        branch: String,
    },
    /// Join a friend in the game they're playing, where it says it can be
    /// joined: it starts with their session's address. Answered as
    /// [`Request::Launch`] is.
    JoinGame(Person),
    /// Install a game's files in `language` (one of
    /// [`Branches::languages`]) from now on. Answered as
    /// [`Request::ChooseBranch`] is.
    ChooseLanguage {
        /// The game.
        game: GameId,
        /// The language, by the store's name.
        language: String,
    },
    /// A beta code for a game. Answered with [`Response::Branches`], the
    /// branches it unlocked among them; [`ErrorKind::Store`] if it unlocked
    /// none.
    UnlockBranches {
        /// The game.
        game: GameId,
        /// The code, as the developer gave it.
        code: String,
    },

    /// Where a game's cloud saves stand. Answered with
    /// [`Response::SaveStatus`]; asks the store, so it waits on the network.
    SaveStatus(GameId),
    /// Sync a game's cloud saves now, whichever way is due: the cloud's
    /// newer save down (local files backed up first), or changed local
    /// saves up. Not while the game runs. [`Event::SavesSyncing`] says when
    /// it starts and ends.
    SyncSaves(GameId),
    /// Put one of a game's backups back in its save folder, after backing
    /// up the saves there now. Not while the game runs. The restored save
    /// counts as this computer's newest, so it goes up after the next
    /// session. [`Event::SavesSyncing`] brackets it.
    RestoreBackup {
        /// The game.
        game: GameId,
        /// The backup, by [`SaveBackup::id`].
        backup: String,
    },
    /// Stop showing a game's [`SaveStatus::notice`].
    DismissSaveNotice(GameId),
    /// Where an installed game keeps its saves on this computer when its
    /// service keeps none (or it has no service), found in Ludusavi's list
    /// or chosen by the user, with its backups. Answered with
    /// [`Response::LocalSaves`].
    LocalSaves(GameId),
    /// Back up a game's saves on this computer now (its
    /// [`LocalSaves::folder`]).
    BackUpSaves(GameId),
    /// Keep a game's saves in this folder, or (`None`) where Ludusavi's list
    /// says again.
    SetSavesFolder {
        /// The game.
        game: GameId,
        /// The folder.
        folder: Option<PathBuf>,
    },

    /// A game's achievements and the account's progress in them. Answered
    /// with [`Response::Achievements`]: the last known at once (asking the
    /// store the first time), then [`Event::AchievementsChanged`] if a
    /// fresh look differs.
    Achievements(GameId),

    /// The game services the daemon has, and what each can do. Answered
    /// with [`Response::Services`].
    Services,

    /// A service account's friends and requests, with names and when each
    /// was last online. Answered with [`Response::Friends`]; asks the
    /// service.
    Friends(Source),
    /// Someone's profile. Answered with [`Response::Profile`]: the last
    /// known at once (asking their service the first time), then
    /// [`Event::ProfileChanged`] if a fresh look differs.
    Profile(Person),
    /// The user's status on a service. Answered with
    /// [`Response::OwnStatus`].
    OwnStatus(Source),
    /// Show the user as this to their friends on a service; kept for next
    /// time.
    SetStatus {
        /// The service.
        source: Source,
        /// What friends see.
        status: Status,
    },
    /// A game's achievements, with when someone unlocked each beside when
    /// the user did. Answered with [`Response::Compared`]: the last known
    /// at once (asking their service the first time), then
    /// [`Event::ComparedChanged`] if a fresh look differs.
    CompareAchievements {
        /// The other account (the user's own gives theirs twice).
        person: Person,
        /// The game's achievements, by [`FriendGame::achievement_set`].
        achievement_set: String,
    },
    /// The conversations on a service: friends talked with lately, and
    /// group chats. Answered with [`Response::Conversations`]: the last
    /// known at once, then [`Event::ConversationsChanged`] if a fresh look
    /// differs.
    Conversations(Source),
    /// The recent messages in a conversation, which counts as read.
    /// Answered with [`Response::Messages`]: the last known at once, then
    /// [`Event::MessagesChanged`] if a fresh look differs.
    Messages(Chat),
    /// Leave a group chat. Answered with [`Response::Done`].
    LeaveChat(Chat),
    /// Send a message to a conversation. Answered with [`Response::Done`]
    /// once the service has it; [`Event::Message`] brings it to every
    /// window.
    SendMessage {
        /// The conversation.
        chat: Chat,
        /// What it says.
        text: String,
    },
    /// Give someone a name only the user sees; an empty one takes it
    /// away. Answered with [`Response::Done`]; the list changes after.
    SetNickname {
        /// Who.
        person: Person,
        /// The name.
        nickname: String,
    },
    /// Block someone (`block`), or unblock them. Answered with
    /// [`Response::Done`]; the list changes after.
    SetBlocked {
        /// Who.
        person: Person,
        /// Blocked, or not.
        block: bool,
    },
    /// Accept a friend request from this account, or send one.
    Befriend(Person),
    /// Remove a friend, or decline or cancel a request.
    Unfriend(Person),
    /// An address that opens a service's shop signed in as its account.
    /// Answered with [`Response::WebSignIn`].
    WebSignIn(Source),
    /// Send a friend request to the account with this display name on a
    /// service. Answered with [`ErrorKind::Store`] if there's no such
    /// account.
    AddFriend {
        /// The service.
        source: Source,
        /// Their display name.
        name: String,
    },
    /// What a link a service's shop asked its own launcher by means
    /// ([`crate::Shop::launcher_scheme`]). Answered with
    /// [`Response::ShopLink`].
    ShopLink {
        /// The service.
        source: Source,
        /// The link.
        url: String,
    },

    /// The user's preferences. Answered with [`Response::Preferences`].
    Preferences,
    /// Replace the user's preferences.
    SetPreferences(Preferences),
    /// The tools that run alongside games, and whether each is installed.
    /// Answered with [`Response::Tools`].
    Tools,
    /// The Proton builds installed, by name, to choose from. Answered with
    /// [`Response::ProtonBuilds`].
    ProtonBuilds,
    /// What runs Windows games, and whether it's set up. Answered with
    /// [`Response::Runners`].
    Runners,
    /// Set up what runs Windows games now, instead of at the first start:
    /// the Steam Linux Runtime and GE-Proton, through umu-launcher.
    /// [`Event::RunnerSetup`] reports how it goes.
    SetUpRunners,

    /// A store's account, as the window shows it. Answered with
    /// [`Response::Account`].
    Account(Source),
    /// Show the store's own client, which Skiff runs games beside, to be
    /// signed in to (or to another account): Steam's, hidden in Skiff's
    /// Flatpak (decision 0023). Answered with [`Response::Done`] once it
    /// shows; [`Event::AccountChanged`] follows once it's signed in.
    SignInClient(Source),
    /// Where the user signs in to a store in their browser. Answered with
    /// [`Response::SignInUrl`].
    SignInUrl(Source),
    /// Finish signing in with the code the store's page gave the user.
    SignIn {
        /// The store.
        source: Source,
        /// The authorisation code.
        code: String,
    },
    /// Sign out of a store and forget its tokens.
    SignOut(Source),
    /// Begin signing in to a store that signs in in the window
    /// ([`crate::SignInWay::PasswordOrQr`]). Answered with
    /// [`Response::Done`]; how it goes comes as [`Event::SignIn`].
    BeginSignIn {
        /// The store.
        source: Source,
        /// With what.
        with: SignInWith,
    },
    /// The code the store asked for ([`SignInStep::NeedsCode`]).
    SignInCode {
        /// The store.
        source: Source,
        /// The code.
        code: String,
    },
    /// Give up a sign-in under way.
    CancelSignIn(Source),
    /// The games playing now, for a window that opens while some are.
    /// Answered with [`Response::Playing`].
    Playing,
    /// What anti-cheat a game uses and how it stands on Linux. Answered
    /// with [`Response::AntiCheat`].
    AntiCheat(GameId),
    /// A game's news: its developer's own posts, patch notes among them,
    /// newest first. Answered with [`Response::News`]; asks its service.
    News(GameId),
    /// A game's Workshop: the items the account subscribes to, and where
    /// each stands. Answered with [`Response::Workshop`]; any not yet
    /// downloaded, or out of date, start downloading, and how that goes
    /// comes as [`Event::WorkshopChanged`].
    Workshop(GameId),
}

/// What a sign-in begins with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignInWith {
    /// The account's name and password.
    Password {
        /// The account's sign-in name.
        name: String,
        /// Its password. The daemon sends it to the store encrypted, and
        /// keeps it nowhere.
        password: String,
    },
    /// A QR code for the store's phone app to scan.
    Qr,
}

/// How a sign-in in the window is going.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignInStep {
    /// Show this address as a QR code (it changes while waiting).
    Qr(String),
    /// The password was taken; the store wants a code
    /// ([`Request::SignInCode`]). `email`: sent to this address (hinted,
    /// "m•••@gmail.com"), else from the store's phone app.
    NeedsCode {
        /// Where the code was sent, if by email.
        email: Option<String>,
    },
    /// The store wants the sign-in approved in its phone app. `or_code`: a
    /// code from the app works too.
    NeedsApproval {
        /// A code from the app is taken instead.
        or_code: bool,
    },
    /// A code was wrong; another can be tried.
    WrongCode,
    /// It failed; start again.
    Failed(String),
    /// Signed in ([`Event::AccountChanged`] follows).
    Done,
}

/// The daemon's answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    /// The request succeeded and has nothing to report.
    Done,
    /// The connection is accepted.
    Welcome {
        /// The daemon's own version, for display ("skiffd 0.1.0").
        daemon: String,
    },
    /// The library.
    Library(Vec<Game>),
    /// The imported game's new identifier.
    Imported(GameId),
    /// A game's launch settings.
    Settings(GameSettings),
    /// The new job's identifier.
    Queued(JobId),
    /// The job list, queue order first, then finished jobs newest first.
    Jobs(Vec<Job>),
    /// A store's account, as the window shows it.
    Account(AccountState),
    /// What a game's data takes on disk, besides its files.
    GameData(ByteCount),
    /// A game's launcher for the app grid.
    AppGridLauncher(AppGridLauncher),
    /// The user's preferences.
    Preferences(Preferences),
    /// The tools that run alongside games.
    Tools(Vec<Tool>),
    /// The Proton builds installed, newest first.
    ProtonBuilds(Vec<String>),
    /// What runs Windows games.
    Runners(Runners),
    /// How a game is rated for running on Linux.
    Compatibility(Compatibility),
    /// A wishlist, in the user's order; `None` where the service has none.
    Wishlist(Option<Vec<Wished>>),
    /// The page to open in the browser.
    SignInUrl(String),
    /// A game's cloud saves; `None` if its store keeps none for it.
    SaveStatus(Option<SaveStatus>),
    /// A game's saves on this computer; `None` if it isn't installed.
    LocalSaves(Option<LocalSaves>),
    /// A game's achievements; `None` if it has none.
    Achievements(Option<Achievements>),
    /// The Flatpak games installed, by name.
    Flatpaks(Vec<Flatpak>),
    /// The game services.
    Services(Vec<ServiceInfo>),
    /// How to open the shop signed in; `None` when signed out.
    WebSignIn(Option<crate::ShopSignIn>),
    /// What a shop's launcher link asks; `None` if Skiff can't do it.
    ShopLink(Option<ShopAction>),
    /// The account's friends; `None` when signed out.
    Friends(Option<Friends>),
    /// A friend's profile.
    Profile(FriendProfile),
    /// A game's achievements, theirs beside the user's.
    Compared(Compared),
    /// The user's status.
    OwnStatus(OwnStatus),
    /// Where a game could install.
    InstallOptions(InstallOptions),
    /// What installing a game takes: its required parts, and each
    /// optional part besides.
    InstallSizes {
        /// How much downloading its required parts takes.
        download: ByteCount,
        /// How much room they take once installed.
        size: ByteCount,
        /// The optional parts a player may add.
        parts: Vec<OptionalPart>,
    },
    /// A game's branches; `None` where it has none to choose (its service
    /// has no branches, or something else installed it).
    Branches(Option<Branches>),
    /// Messages in a conversation, oldest first.
    Messages(Vec<ChatMessage>),
    /// A service's conversations, the latest first.
    Conversations(Vec<Conversation>),
    /// Each game playing now ([`Event::GameStarted`] and not yet exited),
    /// and how long it has been.
    Playing(Vec<(GameId, Duration)>),
    /// A game's anti-cheat; `None` where none is known of.
    AntiCheat(Option<AntiCheat>),
    /// A game's news, newest first.
    News(Vec<NewsPost>),
    /// A game's Workshop; `None` if it has none.
    Workshop(Option<Workshop>),
}

/// A conversation: with one friend, or a group chat.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Chat {
    /// With a friend.
    Friend(Person),
    /// A group chat on a service, by its id there.
    Group {
        /// The service.
        source: Source,
        /// The group chat's id at the service.
        id: String,
    },
}

impl Chat {
    /// The service it's on.
    pub fn source(&self) -> Source {
        match self {
            Chat::Friend(person) => person.source,
            Chat::Group { source, .. } => *source,
        }
    }
}

/// A conversation as the list of chats shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    /// Which it is.
    pub chat: Chat,
    /// The friend's or the group's name.
    pub name: String,
    /// Its last message, if the service says.
    pub last: Option<ChatMessage>,
    /// When it last had a message.
    pub at: UnixTime,
    /// Messages not yet seen; for a group, 1 while any are.
    pub unread: u32,
    /// For a group: how many of its members are on.
    pub members_on: Option<u32>,
    /// For a group: its members' names, the user's left out.
    pub members: Vec<String>,
}

/// A game on the account's wishlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wished {
    /// The game.
    pub game: GameId,
    /// Its name.
    pub title: String,
    /// When it was added.
    pub added: UnixTime,
    /// Its price now, as the store writes it ("£7.99"); `None` where it has
    /// none (not out yet).
    pub price: Option<String>,
    /// Its price before the discount, where it's discounted.
    pub was: Option<String>,
    /// The discount, in percent; 0 when there's none.
    pub discount: u32,
    /// When the discount ends, if the store says.
    pub sale_ends: Option<UnixTime>,
    /// Its small picture, kept on this computer.
    pub picture: Option<PathBuf>,
    /// Its page in the store.
    pub store_page: String,
}

/// How a game is rated for running on Linux, where it's rated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compatibility {
    /// ProtonDB's summary of its players' reports ("platinum", "gold",
    /// "silver", "bronze", "borked").
    pub protondb: Option<String>,
}

/// One of a game's news posts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsPost {
    /// Its title.
    pub title: String,
    /// When it was posted.
    pub date: UnixTime,
    /// It's the notes of an update.
    pub patch_notes: bool,
    /// Where it's read in full on the service's site.
    pub url: String,
    /// Its text, in blocks.
    pub blocks: Vec<NewsBlock>,
}

/// A block of a news post's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NewsBlock {
    /// A heading.
    Heading(String),
    /// A paragraph.
    Paragraph(String),
    /// An item of a list.
    Item(String),
}

/// A game's Workshop: the items the account subscribes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workshop {
    /// The items, last updated first.
    pub items: Vec<WorkshopItem>,
    /// The folder they're kept in, one folder each by its id.
    pub folder: String,
}

/// One Workshop item the account subscribes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopItem {
    /// Its id.
    pub id: u64,
    /// Its title.
    pub title: String,
    /// Its files' size.
    pub size: u64,
    /// When it was last updated.
    pub updated: UnixTime,
    /// Where its download stands.
    pub state: WorkshopState,
}

/// Where a Workshop item's download stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkshopState {
    /// Downloaded, and up to date.
    Ready,
    /// Waiting its turn to download, or to update.
    Waiting,
    /// Downloading: this much of this much.
    Downloading {
        /// Bytes in place.
        done: u64,
        /// Bytes in all.
        total: u64,
    },
    /// Its download failed.
    Failed(String),
    /// It has no files to download (a collection, or an item taken down).
    NoFiles,
}

/// What anti-cheat a game uses, and how it stands on Linux.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntiCheat {
    /// The systems it uses ("BattlEye", "Easy Anti-Cheat", "VAC").
    pub systems: Vec<String>,
    /// One of them runs in the kernel, as its store says.
    pub kernel: bool,
    /// Whether it lets the game run on Linux and Proton.
    pub linux: AntiCheatLinux,
    /// The risk of a ban playing online through Skiff; `None` where it
    /// isn't judged (a game launched through its store's own sign-in, as
    /// Epic's are).
    pub ban_risk: Option<BanRisk>,
    /// Where this comes from ("Steam", "AreWeAntiCheatYet", "Game files").
    pub sources: Vec<String>,
}

/// How a game's anti-cheat stands on Linux and Proton.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AntiCheatLinux {
    /// Its developer turned Linux support on.
    Supported,
    /// It runs, though not officially supported.
    Running,
    /// It used to, or should, but doesn't now.
    Broken,
    /// Its developer chose not to allow Linux.
    Denied,
    /// Not known.
    Unknown,
}

/// How likely playing a game online through Skiff is to get its account
/// banned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BanRisk {
    /// No anti-cheat that bans for this.
    No,
    /// Its anti-cheat may take a launch outside its store for cheating.
    Possible,
    /// Its anti-cheat doesn't allow Linux: online play may be banned.
    Yes,
}

/// A game's branches, and the one it installs from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branches {
    /// The public branch first, then the newest; those behind a code only
    /// once it's given.
    pub list: Vec<Branch>,
    /// The branch it installs from, by [`Branch::name`].
    pub chosen: String,
    /// Whether some branch needs a code no one's given yet.
    pub locked: bool,
    /// The languages its files come in, by the store's names ("english",
    /// "german"), English first.
    pub languages: Vec<String>,
    /// The language it installs, of those.
    pub language: String,
}

/// One of a game's branches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    /// Its name at the store ("public", "beta").
    pub name: String,
    /// What its developer says of it.
    pub description: Option<String>,
}

/// One message in a chat with a friend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Sent by the user (rather than the friend).
    pub mine: bool,
    /// In a group, who sent it (their name), when not the user.
    pub from: Option<String>,
    /// What it says.
    pub text: String,
    /// When it was sent.
    pub at: UnixTime,
}

/// What installing a game takes, and where it could go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallOptions {
    /// How much downloading it takes, if known yet.
    pub download: Option<ByteCount>,
    /// How much room it takes once installed, if known yet.
    pub size: Option<ByteCount>,
    /// The optional parts a player may add, once the sizes are known.
    pub parts: Vec<OptionalPart>,
    /// The drives it could install to: the home folder's first.
    pub drives: Vec<Drive>,
    /// The drive to offer first, as an index into `drives`: the one holding
    /// the install folder from Settings.
    pub chosen: Option<usize>,
    /// The game being downloaded now, by title, if another download is
    /// under way: this one would wait for it.
    pub after: Option<String>,
}

/// An add-on a player may include with a game: a part of its build they
/// may leave out (a selective download: extra textures, voices), or a DLC
/// the account owns. A DLC's identifier starts `dlc:`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionalPart {
    /// The store's identifier for it.
    pub id: String,
    /// What to call it.
    pub title: String,
    /// A line about it.
    pub description: String,
    /// Chosen unless the player says otherwise.
    pub default: bool,
    /// How much more downloading it takes.
    pub download: ByteCount,
    /// How much more room it takes.
    pub size: ByteCount,
    /// It's a DLC (installed from its own build into the game's folder),
    /// not a part of the game's build.
    pub dlc: bool,
    /// It has files to install; a DLC without is an unlock the game reads
    /// from the account, always there.
    pub installable: bool,
}

/// A drive a game could install to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drive {
    /// What to call it: "Home", or its folder's name.
    pub name: String,
    /// A line about where it is: "Your home folder", or where it's mounted.
    pub hint: String,
    /// Where it's mounted.
    pub mount: PathBuf,
    /// The folder games go in on it (each in a folder for its store, then
    /// its own): the install folder from Settings, `~/Games`, or `Games` at
    /// its top.
    pub root: PathBuf,
    /// Its size.
    pub total: ByteCount,
    /// The room left on it.
    pub free: ByteCount,
}

/// Where a game's cloud saves stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveStatus {
    /// Which side is newer.
    pub state: SaveState,
    /// When the local save files last changed, if there are any.
    pub local_saved: Option<UnixTime>,
    /// How many local save files there are.
    pub local_files: u32,
    /// When the newest cloud save was made, if there is one.
    pub cloud_saved: Option<UnixTime>,
    /// Whether Skiff on this computer sent the newest cloud save.
    pub cloud_from_here: bool,
    /// How many saves the store keeps for the game, the newest included.
    pub cloud_saves: u32,
    /// The backups of local saves Skiff has made for the game, newest
    /// first.
    pub backups: Vec<SaveBackup>,
    /// The local save folder; empty while the game isn't installed.
    pub folder: PathBuf,
    /// Where the backups are.
    pub backups_folder: PathBuf,
    /// When the last sync finished, if one has.
    pub synced: Option<UnixTime>,
    /// Why the last sync failed, if it did.
    pub problem: Option<String>,
    /// Something about a recent sync the player should hear, until they
    /// dismiss it ([`Request::DismissSaveNotice`]).
    pub notice: Option<SaveNotice>,
}

/// Where a game keeps its saves on this computer, when no service syncs
/// them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSaves {
    /// The folder; `None` if Skiff doesn't know it (the game isn't in
    /// Ludusavi's list, or hasn't saved yet) and the user hasn't chosen one.
    pub folder: Option<PathBuf>,
    /// The user chose it, rather than Ludusavi's list.
    pub chosen: bool,
    /// How many files are in it.
    pub files: u32,
    /// When they last changed, if there are any.
    pub saved: Option<UnixTime>,
    /// The backups made of it, newest first.
    pub backups: Vec<SaveBackup>,
    /// Where the backups are.
    pub backups_folder: PathBuf,
}

/// An installed Flatpak that files itself under Game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flatpak {
    /// Its application id, for [`Request::AddFlatpak`].
    pub app: String,
    /// Its name.
    pub name: String,
    /// Its icon (a PNG or SVG), if it exports one.
    pub icon: Option<PathBuf>,
    /// The library already has it.
    pub added: bool,
}

/// A copy of a game's local saves, made before something replaced them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveBackup {
    /// Its name, for [`Request::RestoreBackup`].
    pub id: String,
    /// When it was made.
    pub made: UnixTime,
    /// What replaced the saves it holds.
    pub reason: BackupReason,
    /// How many files it holds.
    pub files: u32,
    /// How much they take.
    pub size: ByteCount,
}

/// Why a backup of local saves was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupReason {
    /// A newer save came down from the store.
    Download,
    /// The player restored another backup.
    Restore,
    /// The player backed them up.
    ByHand,
    /// Made by something Skiff doesn't know.
    Other,
}

/// A sync the player should hear about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveNotice {
    /// The store's newer save replaced this computer's, which went into a
    /// backup.
    UsedNewer {
        /// When.
        at: UnixTime,
        /// When this computer's replaced saves were last saved.
        replaced: Option<UnixTime>,
    },
    /// A sync around playing failed; the game played with the saves on
    /// this computer.
    Failed {
        /// When.
        at: UnixTime,
        /// Why.
        problem: String,
    },
}

/// A game's achievements, and the account's progress.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Achievements {
    /// Every achievement, in the store's order.
    pub list: Vec<Achievement>,
    /// Whether the account's progress was read; without it none show as
    /// unlocked.
    pub progress_known: bool,
}

/// One achievement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Achievement {
    /// The store's name for it.
    pub id: String,
    /// What it's called: its unlocked name once unlocked.
    pub title: String,
    /// What it asks, or once unlocked what was done.
    pub description: String,
    /// The store hides it until it's unlocked.
    pub hidden: bool,
    /// The experience it's worth.
    pub xp: u32,
    /// How many players have it, as a percentage, if the store says.
    pub rarity: Option<f32>,
    /// When the account unlocked it.
    pub unlocked: Option<UnixTime>,
    /// Its picture (locked or unlocked, as it stands), once fetched.
    pub icon: Option<PathBuf>,
}

/// Which side of a game's cloud saves is newer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveState {
    /// Both sides hold the same saves.
    InSync,
    /// The cloud has a newer save; it comes down before the next start.
    CloudNewer,
    /// The local saves changed since the last sync; they go up after the
    /// next session, or on a sync now.
    LocalNewer,
    /// Never synced on this computer: the first sync settles it.
    NotSynced,
    /// No saves on either side yet.
    Empty,
    /// The game isn't installed: the store keeps saves for it, which come
    /// down when it's first played.
    NotInstalled,
}

/// A store account, as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The account's identifier at the store.
    pub id: String,
    /// The account's display name.
    pub name: String,
}

/// A store's account, as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountState {
    /// The account signed in, if one is.
    pub account: Option<Account>,
    /// Why it was signed out without being asked ("Your sign-in expired"),
    /// until it's signed in again or the user signs out.
    pub signed_out: Option<String>,
    /// The store's own client, where Skiff runs games beside one.
    pub client: Option<ClientAccount>,
}

/// Who the store's own client (Steam's, hidden: decision 0023) is signed
/// in as, set beside the account Skiff is signed in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientAccount {
    /// The same account as Skiff's: its games run.
    Same,
    /// No account yet: it asks once, then remembers it.
    NotSignedIn,
    /// Another account, by its name: the games of Skiff's may not start.
    Other(String),
    /// Starting, to be signed in to: its first start downloads it.
    Starting,
    /// Its window is open, to be signed in to.
    SigningIn,
}

/// What a window shows when a notification is pressed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shown {
    /// A game's page: it was installed or updated.
    Game(GameId),
    /// The Downloads page: something there failed, and says why.
    Downloads,
}

/// Something the daemon reports without being asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// A game was added or changed. Carries the whole game, so clients
    /// replace their copy instead of patching it.
    GameChanged(Box<Game>),
    /// A game left the library.
    GameRemoved(GameId),
    /// A game's launch settings changed.
    SettingsChanged(GameId, GameSettings),
    /// A job was added or changed.
    JobChanged(Job),
    /// A job was cleared from the list.
    JobRemoved(JobId),
    /// The queue's order changed; every job, in its new order.
    JobOrder(Vec<JobId>),
    /// A game is getting ready to start: the steps reached so far, the last
    /// under way, and where its output goes.
    GameStarting {
        /// The game.
        game: GameId,
        /// Where getting it ready stands.
        progress: StartProgress,
        /// The game's log.
        log: PathBuf,
    },
    /// A game started: its own program is running.
    GameStarted(GameId),
    /// The service is stopping so a fresh Skiff can start
    /// ([`Request::Restart`]): the window starts one once it's gone.
    Restarting,
    /// The user pressed one of the service's notifications: a window
    /// shows `what` and comes forward, with `token` (the desktop's
    /// activation token, if it gave one) so it's allowed to.
    Show {
        /// The page to show.
        what: Shown,
        /// The desktop's activation token, if it gave one.
        token: Option<String>,
    },
    /// A game exited.
    GameExited {
        /// The game.
        game: GameId,
        /// How long this session lasted.
        played: Duration,
        /// Something the user should know of how it went ("It closed at
        /// once: it may need the Steam client"), if anything.
        note: Option<String>,
    },
    /// The user's preferences changed.
    PreferencesChanged(Preferences),
    /// A store's account changed: signed in or out, or its client's.
    AccountChanged(Source, AccountState),
    /// How a sign-in in the window is going.
    SignIn(Source, SignInStep),
    /// A game's cloud saves started or finished syncing. Once finished, its
    /// [`Request::SaveStatus`] has changed.
    SavesSyncing {
        /// The game.
        game: GameId,
        /// Whether a sync is under way.
        syncing: bool,
    },
    /// Setting up what runs Windows games moved on.
    RunnerSetup(RunnerSetup),
    /// A service's friends or requests changed; [`Request::Friends`] has
    /// the new list.
    FriendsChanged(Source),
    /// A friend came on, changed status or activity, or went off (`None`).
    PresenceChanged {
        /// The friend.
        person: Person,
        /// What they show now.
        presence: Option<Presence>,
    },
    /// The user's status on a service changed, or its connection came or
    /// went.
    OwnStatusChanged(Source, OwnStatus),
    /// A message between the user and a friend, from either (the user's
    /// own from another window or device too).
    Message {
        /// The conversation.
        chat: Chat,
        /// The message.
        message: ChatMessage,
    },
    /// Where a game's cloud saves stand changed, as a fresh look found
    /// after [`Request::SaveStatus`] answered with what was last known.
    SaveStatusChanged {
        /// The game.
        game: GameId,
        /// Where they stand now; `None` if its service keeps none for it.
        status: Option<SaveStatus>,
    },
    /// A game's achievements changed, as a fresh look found after
    /// [`Request::Achievements`] answered with what was last known.
    AchievementsChanged {
        /// The game.
        game: GameId,
        /// Its achievements; `None` if it has none.
        achievements: Option<Achievements>,
    },
    /// A game's achievements beside someone's changed, as a fresh look
    /// found after [`Request::CompareAchievements`] answered with what was
    /// last known.
    ComparedChanged {
        /// The other account.
        person: Person,
        /// The game's achievements, by [`FriendGame::achievement_set`].
        achievement_set: String,
        /// Theirs beside the user's.
        compared: Compared,
    },
    /// Someone's profile changed, as a fresh look found after
    /// [`Request::Profile`] answered with what was last known.
    ProfileChanged {
        /// Whose.
        person: Person,
        /// It now.
        profile: FriendProfile,
    },
    /// A service's conversations changed, as a fresh look found after
    /// [`Request::Conversations`] answered with what was last known; with
    /// the unread counts that stand.
    ConversationsChanged {
        /// The service.
        source: Source,
        /// Its conversations, the latest first.
        conversations: Vec<Conversation>,
    },
    /// A conversation's messages changed, as a fresh look found after
    /// [`Request::Messages`] answered with what was last known.
    MessagesChanged {
        /// The conversation.
        chat: Chat,
        /// Its messages, oldest first.
        messages: Vec<ChatMessage>,
    },
    /// A game's Workshop items changed: one downloaded, or started to.
    WorkshopChanged {
        /// The game.
        game: GameId,
        /// Its Workshop now.
        workshop: Workshop,
    },
}

/// The account's friends and requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Friends {
    /// Friends, most recently online first.
    pub friends: Vec<Friend>,
    /// Requests to the account, newest first.
    pub incoming: Vec<Friend>,
    /// Requests the account sent, newest first.
    pub outgoing: Vec<Friend>,
    /// People the account blocked.
    pub blocked: Vec<Friend>,
}

/// A friend, or someone with a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Friend {
    /// Their service.
    pub source: Source,
    /// Their account, by the service's identifier.
    pub id: String,
    /// What to call them: the name the user gave them, else theirs.
    pub name: String,
    /// When the friendship or request began.
    pub since: Option<UnixTime>,
    /// When they were last online, if the store says.
    pub last_online: Option<UnixTime>,
    /// How many friends they share with the user.
    pub mutual: u32,
    /// Whether they're on now, and doing what, if the service says;
    /// `None` when offline or not known.
    pub presence: Option<Presence>,
    /// Their picture, small, kept on this computer; `None` until it's
    /// fetched, or if they have none.
    pub picture: Option<std::path::PathBuf>,
}

/// Someone's status on a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// On, and around.
    Online,
    /// On, but away.
    Away,
    /// On, not to be disturbed.
    DoNotDisturb,
    /// Shown as offline.
    Offline,
}

/// What someone online is showing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    /// Their status.
    pub status: Status,
    /// What they're doing ("Playing Fortnite"), if they say.
    pub activity: Option<String>,
    /// What their game says they're doing in it ("In a match, 3 of 4"),
    /// if it says.
    pub detail: Option<String>,
    /// Whether their game says it can be joined ([`Request::JoinGame`]).
    pub join: bool,
}

/// The user's own status on a service, and whether Skiff is connected to
/// show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnStatus {
    /// What friends see.
    pub status: Status,
    /// Connected to the service's chat.
    pub connected: bool,
}

/// A friend's profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendProfile {
    /// Their picture, fetched.
    pub picture: Option<PathBuf>,
    /// Their achievements in each game; `None` if they keep their profile
    /// private.
    pub games: Option<Vec<FriendGame>>,
}

/// A game's achievements, an account's unlocks beside the user's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compared {
    /// Each achievement, with its picture and rarity; `unlocked` is unused.
    pub list: Vec<ComparedAchievement>,
    /// Whether their unlocks are known (not, if their profile is private).
    pub theirs_known: bool,
    /// Whether the user's are known.
    pub yours_known: bool,
}

/// One achievement, compared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparedAchievement {
    /// The achievement, named as unlocked if either has it.
    pub achievement: Achievement,
    /// When they unlocked it (time 0 if the service gave none).
    pub theirs: Option<UnixTime>,
    /// When the user did.
    pub yours: Option<UnixTime>,
}

/// A friend's achievements in one game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendGame {
    /// The game's name.
    pub title: String,
    /// Its achievements, by the service's own name for them, to compare
    /// ([`Request::CompareAchievements`]).
    pub achievement_set: String,
    /// The game, if it's in the user's library.
    pub game: Option<GameId>,
    /// How many the friend has unlocked.
    pub unlocked: u32,
    /// How many it has.
    pub total: u32,
    /// How many the user has unlocked, if they have it and that's known.
    pub yours: Option<u32>,
}

/// What runs Windows games, as installed now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runners {
    /// umu-launcher, which starts them.
    pub umu: Option<RunnerPart>,
    /// The Steam Linux Runtime, the libraries they run against.
    pub runtime: Option<RunnerPart>,
    /// The Proton builds installed, newest first.
    pub proton: Vec<RunnerPart>,
    /// Whether a game could start without waiting for any of these to
    /// download: umu, the runtime, and the Proton build Windows games use.
    pub ready: bool,
    /// How setting them up is going, if it is.
    pub setting_up: Option<SetupStep>,
}

/// One thing that runs Windows games.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerPart {
    /// What it's called ("GE-Proton", "Proton-CachyOS Latest").
    pub name: String,
    /// Its version, if it says.
    pub version: Option<String>,
    /// Who keeps it.
    pub keeper: Keeper,
}

/// Who installed a runner part and keeps it up to date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keeper {
    /// Skiff: built into its Flatpak.
    Skiff,
    /// umu-launcher.
    Umu,
    /// Found in Steam's folders.
    Steam,
}

/// A step of setting up what runs Windows games.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupStep {
    /// umu downloading GE-Proton.
    Proton,
    /// umu downloading the Steam Linux Runtime.
    Runtime,
    /// Trying them out.
    Checking,
}

/// How setting up what runs Windows games went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunnerSetup {
    /// Under way, at this step.
    Step(SetupStep),
    /// Finished; [`Request::Runners`] has changed.
    Done,
    /// Stopped, for this reason.
    Failed(String),
}

/// A step on the way to a game starting, as its runner reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartStep {
    /// Skiff setting up umu-launcher, which runs Windows games.
    Tools,
    /// umu fetching GE-Proton, the default Proton build.
    Proton,
    /// umu updating its runtime container.
    Runtime,
    /// Proton creating or updating the game's Windows files (its prefix).
    Prefix,
    /// Proton's fixes for the game being applied.
    Fixes,
    /// Windows runtime libraries being installed (winetricks).
    Libraries,
    /// The game's newer cloud save coming down.
    Saves,
    /// Preparing the Steam Vulkan pipeline cache.
    Shaders,
    /// Starting the Steam client, hidden, for the game to run beside.
    Steam,
    /// The Steam client is waiting for an answer before it starts the game
    /// (to be signed in to, another session to end): it shows in Steam.
    SteamAsking,
    /// Valve's anti-cheat runtime for Proton being installed or updated.
    AntiCheat,
}

/// Where getting a game ready to start stands (option FD): every step it
/// takes, known before it begins, so none appears midway.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartProgress {
    /// The steps, in order; starting the game itself follows them.
    pub plan: Vec<StartStep>,
    /// How many are done; `plan.len()` once the game itself is starting.
    pub done: usize,
    /// Work that couldn't be foreseen (umu updating its runtime, the
    /// Steam client waiting on the user), shown under the current step.
    pub aside: Option<StartStep>,
    /// How far through the current step, where it can tell (preparing
    /// shaders), in percent.
    pub percent: Option<u8>,
}

impl StartProgress {
    /// Progress through `plan`, nothing done yet.
    pub fn new(plan: Vec<StartStep>) -> StartProgress {
        StartProgress {
            plan,
            done: 0,
            aside: None,
            percent: None,
        }
    }

    /// `step` is under way: a step of the plan becomes the current one
    /// (those before it done); any other is the aside. Whether anything
    /// changed.
    pub fn reach(&mut self, step: StartStep) -> bool {
        match self.plan.iter().position(|planned| *planned == step) {
            Some(at) if at > self.done || self.aside.is_some() && at == self.done => {
                self.done = self.done.max(at);
                self.aside = None;
                self.percent = None;
                true
            }
            Some(_) => false,
            None if self.aside != Some(step) => {
                self.aside = Some(step);
                self.percent = None;
                true
            }
            None => false,
        }
    }

    /// Every step is done: the game itself is starting.
    pub fn finish(&mut self) {
        self.done = self.plan.len();
        self.aside = None;
        self.percent = None;
    }
}

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    /// What kind of failure, for code to act on.
    pub kind: ErrorKind,
    /// What went wrong, for people.
    pub message: String,
}

impl Error {
    /// An error of `kind`, explained by `message`.
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Error {
        Error {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// The kinds of failure a client may want to tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorKind {
    /// The client and daemon speak different protocol versions.
    VersionMismatch,
    /// A request came before [`Request::Hello`], or after a refused one.
    NotWelcomed,
    /// No game has that identifier.
    UnknownGame,
    /// No job has that identifier.
    UnknownJob,
    /// The request doesn't fit the game's state (updating a game that isn't
    /// installed, installing one twice).
    WrongState,
    /// The store needs the user to sign in first.
    NotSignedIn,
    /// The store couldn't be reached or refused the request.
    Store,
    /// Reading or writing files failed.
    Io,
    /// The request was malformed (an empty title, a relative path).
    Invalid,
    /// A game's cloud saves couldn't be brought down before it started, so
    /// it wasn't: [`Request::LaunchWithoutSaves`] starts it anyway.
    SavesUnavailable,
    /// The service can't do this: the game's store doesn't offer it, or this
    /// version of Skiff doesn't support it yet.
    Unsupported,
    /// A fault in the daemon.
    Internal,
    /// Stopped by the player before it finished: a game's start
    /// ([`Request::Stop`] while it was getting ready).
    Cancelled,
}

#[cfg(test)]
mod start_progress_tests {
    use super::{StartProgress, StartStep};

    #[test]
    fn steps_of_the_plan_move_along_it_and_others_go_aside() {
        let mut progress =
            StartProgress::new(vec![StartStep::Steam, StartStep::Saves, StartStep::Prefix]);
        assert!(progress.reach(StartStep::Saves));
        assert_eq!(progress.done, 1, "Steam done, saves under way");
        assert!(progress.reach(StartStep::Runtime));
        assert_eq!(progress.aside, Some(StartStep::Runtime));
        assert!(!progress.reach(StartStep::Runtime), "already said");
        assert!(!progress.reach(StartStep::Steam), "never back");
        assert!(progress.reach(StartStep::Prefix));
        assert_eq!((progress.done, progress.aside), (2, None));
        progress.finish();
        assert_eq!(progress.done, 3);
    }
}

/// A game's launcher for the desktop's app grid, as the Dynamic Launcher
/// portal takes it (decision 0025).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppGridLauncher {
    /// Its desktop file's id (`io.github.Mars7x.Skiff.game.steam_620.desktop`).
    pub desktop_id: String,
    /// The game's name.
    pub name: String,
    /// Its icon, a PNG.
    pub icon: Vec<u8>,
    /// The desktop entry, its `Exec` as Skiff runs it (the portal puts
    /// `flatpak run` around it).
    pub entry: String,
    /// The window name it carries (`StartupWMClass`).
    pub class: String,
}
