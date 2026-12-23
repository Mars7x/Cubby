//! The window's copy of the service's state.
//!
//! `Store` is a Skaera entity: views read it, and it notifies them when an
//! event from `cubbyd` changes it. It never changes on its own; an action
//! sends a request, and the change arrives back as an event
//! (`docs/design.md`, "The service is always the truth").

use crate::client::{Connection, Opened, RequestError};
use cubby_core::{
    Game, GameId, GameSettings, InstallState, Job, JobId, JobKind, JobState, Preferences, Source,
    Tool,
};
use cubby_proto::{
    Account, Achievements, Chat, Event, Features, Friend, FriendProfile, Friends, InstallOptions,
    Person, Request, Response, RunnerSetup, Runners, SaveStatus, ServiceInfo, SetupStep,
};
use skaera::{AppContext, Context, EventEmitter, SharedString, Task};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Where the connection to the service stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Status {
    /// Connecting, or starting the service.
    Connecting,
    /// Connected; the library is current.
    Ready,
    /// Not connected, and why.
    Failed(SharedString),
}

/// What the store tells views beyond "something changed" (which is
/// `cx.notify`).
#[derive(Debug, Clone)]
pub(crate) enum StoreEvent {
    /// The service refused a request; the view shows why, in a notice.
    Refused(SharedString),
    /// How a sign-in in the window is going.
    SignIn(Source, cubby_proto::SignInStep),
    /// A service's account was signed out, asked or not: what the window
    /// keeps of it (the shop's sign-in) goes too.
    SignedOut(Source),
    /// A notification was pressed: show this, and come forward with the
    /// desktop's activation token.
    Show(cubby_proto::Shown, Option<String>),
}

#[cfg(all(test, feature = "ui-tests"))]
thread_local! {
    /// Every request sent on this thread, for tests of the window
    /// ([`Store::sent_for_test`]).
    static SENT: std::cell::RefCell<Vec<Request>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// How long after losing the service the window tries again by itself.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(3);
impl EventEmitter<StoreEvent> for Store {}

/// A game getting ready to start, as the service reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Starting {
    /// Its steps, and how far it is through them.
    pub(crate) progress: cubby_proto::StartProgress,
    /// Where the game's output goes.
    pub(crate) log: std::path::PathBuf,
}

/// A game's cloud saves, as far as the window knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Saves {
    /// Asked for, not yet answered.
    Checking,
    /// The service's answer: `None` if the store keeps no saves for it.
    Known(Option<SaveStatus>),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

/// A game's saves on this computer, as far as the window knows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LocalSavesState {
    /// Asked for, not yet answered.
    Checking,
    /// The daemon's answer: `None` if the game isn't installed.
    Known(Option<cubby_proto::LocalSaves>),
    /// The daemon couldn't say, and why.
    Failed(SharedString),
}

/// A game's news, as far as the window knows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NewsState {
    /// Asked for, not yet answered.
    Checking,
    /// The posts, newest first.
    Known(Vec<cubby_proto::NewsPost>),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

/// A game's Workshop, as far as the window knows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WorkshopShown {
    /// Asked for, not yet answered.
    Checking,
    /// The service's answer: `None` if the game has no Workshop.
    Known(Option<cubby_proto::Workshop>),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

#[derive(Debug, Clone)]
pub(crate) enum AchievementsState {
    /// Asked for, not yet answered.
    Checking,
    /// The service's answer: `None` if the game has none.
    Known(Option<Achievements>),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

/// The friends list, as far as the window knows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FriendsState {
    /// Asked for, not yet answered.
    Checking,
    /// The service's answer: `None` signed out.
    Known(Option<Friends>),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

/// A conversation with a friend, as far as the window knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatState {
    /// Asked for, not yet answered.
    Checking,
    /// The messages, oldest first.
    Known(Vec<cubby_proto::ChatMessage>),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

/// Two messages close enough to be the same one, said twice (the user's
/// own, heard both as sent and as echoed back).
fn same_message(a: &cubby_proto::ChatMessage, b: &cubby_proto::ChatMessage) -> bool {
    a.mine == b.mine && a.text == b.text && a.at.0.abs_diff(b.at.0) <= 5
}

/// A friend's profile, as far as the window knows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ProfileState {
    /// Asked for, not yet answered.
    Checking,
    /// The service's answer.
    Known(FriendProfile),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

/// A game's achievements compared with a friend's, as far as known.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ComparedState {
    /// Asked for, not yet answered.
    Checking,
    /// The service's answer.
    Known(cubby_proto::Compared),
    /// The service couldn't say, and why.
    Failed(SharedString),
}

/// Where a game could install and what it takes, as far as known: fetched
/// when its page opens, so the install dialog has it at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct InstallPrep {
    /// The drives and, once read, the sizes.
    pub(crate) options: Option<InstallOptions>,
    /// Why the sizes couldn't be read, if they couldn't.
    pub(crate) sizes_failed: Option<SharedString>,
    /// The build the sizes shown are (or will be) for.
    sizes_for: Option<cubby_core::Platform>,
    /// What each build takes, once read: switching builds in the install
    /// dialog shows them at once.
    known_sizes: HashMap<cubby_core::Platform, BuildSizes>,
    /// The builds whose sizes are being read.
    asking_sizes: HashSet<cubby_core::Platform>,
}

/// What installing one build takes: download, on disk, its add-ons.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BuildSizes {
    download: cubby_core::ByteCount,
    size: cubby_core::ByteCount,
    parts: Vec<cubby_proto::OptionalPart>,
}

impl InstallPrep {
    /// Shows `platform`'s sizes, if known; else none yet.
    fn show_sizes(&mut self, platform: cubby_core::Platform) {
        self.sizes_for = Some(platform);
        let known = self.known_sizes.get(&platform).cloned();
        if let Some(options) = self.options.as_mut() {
            options.download = known.as_ref().map(|sizes| sizes.download);
            options.size = known.as_ref().map(|sizes| sizes.size);
            options.parts = known.map(|sizes| sizes.parts).unwrap_or_default();
        }
    }
}

/// What the store loads from the service on connecting.
struct Loaded {
    games: Vec<Game>,
    jobs: Vec<Job>,
    playing: Vec<(GameId, std::time::Duration)>,
    preferences: Preferences,
    tools: Vec<Tool>,
    services: Vec<ServiceInfo>,
    accounts: BTreeMap<Source, cubby_proto::AccountState>,
    proton_builds: Vec<String>,
}

/// The library as the service last reported it.
/// Where "Check for updates" stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpdatesCheck {
    /// Not checking: the button offers to.
    Idle,
    /// Asked, and the stores haven't all answered.
    Checking,
    /// Just checked, and nothing has an update.
    UpToDate,
}

/// How long the button says a check found nothing.
const UP_TO_DATE_SHOWN: std::time::Duration = std::time::Duration::from_secs(4);

pub(crate) struct Store {
    status: Status,
    /// The service stopped so a fresh Cubby can start (`restart.rs`): the
    /// lost connection is expected, and not reconnected.
    restarting: bool,
    games: BTreeMap<GameId, Game>,
    /// Launch settings of the games whose pages have been opened, kept
    /// current by events.
    settings: HashMap<GameId, GameSettings>,
    /// Settings asked for and not yet answered, so a request isn't repeated.
    loading: HashSet<GameId>,
    /// The download queue, in the service's order.
    jobs: Vec<Job>,
    /// Where the Downloads page's "Check for updates" stands.
    updates_check: UpdatesCheck,
    /// The user's preferences, once loaded.
    preferences: Option<Preferences>,
    /// The tools that run alongside games, as the service found them.
    tools: Vec<Tool>,
    /// The Proton builds installed, newest first.
    proton_builds: Vec<String>,
    /// The game services the daemon has (decision 0018), in the sidebar's
    /// order.
    services: Vec<ServiceInfo>,
    /// The account signed in on each service.
    accounts: BTreeMap<Source, Account>,
    /// Why each service signed out without being asked, until signed in.
    signed_out: BTreeMap<Source, String>,
    /// Who each service's own client is signed in as, where it has one.
    clients: BTreeMap<Source, cubby_proto::ClientAccount>,
    /// The games running now, as the service last said, and since when
    /// (as this window heard).
    running: HashMap<GameId, std::time::Instant>,
    /// Moves "Playing for" on while any game runs: one for all of them.
    playing_ticker: Option<skaera::Task<()>>,
    /// What runs Windows games, once asked.
    runners: Option<Runners>,
    /// Each opened game's branches, where it has some to choose.
    branches: HashMap<GameId, cubby_proto::Branches>,
    /// Each service's wishlist, once asked for.
    wishlists: BTreeMap<Source, Vec<cubby_proto::Wished>>,
    /// How each opened game is rated for Linux, once known.
    compatibility: HashMap<GameId, cubby_proto::Compatibility>,
    /// Each Steam game's news, once asked.
    news: HashMap<GameId, NewsState>,
    workshop: HashMap<GameId, WorkshopShown>,
    /// Each game's anti-cheat, once asked (`None`: none known of).
    anti_cheat: HashMap<GameId, Option<cubby_proto::AntiCheat>>,
    /// Each service's friends list, once asked for.
    friends: BTreeMap<Source, FriendsState>,
    /// The profiles opened, by person.
    profiles: HashMap<Person, ProfileState>,
    /// Conversations opened, by friend.
    chats: HashMap<Chat, ChatState>,
    /// Messages from each friend not yet seen.
    unread: HashMap<Chat, u32>,
    /// The conversation the window shows, whose messages are seen as they
    /// come.
    open_chat: Option<Chat>,
    /// Each service's recent conversations, once asked for.
    conversations: BTreeMap<Source, Vec<cubby_proto::Conversation>>,
    /// The user's status on each service with friends, once asked.
    own_status: BTreeMap<Source, cubby_proto::OwnStatus>,
    /// Games' achievements compared, by person and achievement set.
    compared: HashMap<(Person, String), ComparedState>,
    /// The games getting ready to start: the steps so far, and their logs.
    starting: HashMap<GameId, Starting>,
    /// The cloud saves of the games whose pages have been opened.
    saves: HashMap<GameId, Saves>,
    /// Where the games whose pages have been opened keep their saves on
    /// this computer, when no service syncs them.
    local_saves: HashMap<GameId, LocalSavesState>,
    /// The games whose saves are syncing now.
    syncing: HashSet<GameId>,
    /// The achievements of the games whose pages have been opened.
    achievements: HashMap<GameId, AchievementsState>,
    /// A game page opened before the connection was ready, to load once
    /// it is ([`Store::open_page`]).
    waiting_page: Option<GameId>,
    /// Where games not installed could go, and what they take.
    installs: HashMap<GameId, InstallPrep>,
    connection: Option<Arc<Connection>>,
}

impl Store {
    /// A store that starts connecting at once.
    pub(crate) fn new(cx: &mut Context<'_, Store>) -> Store {
        let mut store = Store {
            status: Status::Connecting,
            restarting: false,
            games: BTreeMap::new(),
            settings: HashMap::new(),
            loading: HashSet::new(),
            jobs: Vec::new(),
            updates_check: UpdatesCheck::Idle,
            preferences: None,
            tools: Vec::new(),
            proton_builds: Vec::new(),
            services: Vec::new(),
            accounts: BTreeMap::new(),
            signed_out: BTreeMap::new(),
            clients: BTreeMap::new(),
            running: HashMap::new(),
            playing_ticker: None,
            runners: None,
            branches: HashMap::new(),
            compatibility: HashMap::new(),
            anti_cheat: HashMap::new(),
            news: HashMap::new(),
            workshop: HashMap::new(),
            wishlists: BTreeMap::new(),
            friends: BTreeMap::new(),
            profiles: HashMap::new(),
            chats: HashMap::new(),
            unread: HashMap::new(),
            open_chat: None,
            conversations: BTreeMap::new(),
            compared: HashMap::new(),
            own_status: BTreeMap::new(),
            starting: HashMap::new(),
            saves: HashMap::new(),
            local_saves: HashMap::new(),
            syncing: HashSet::new(),
            achievements: HashMap::new(),
            waiting_page: None,
            installs: HashMap::new(),
            connection: None,
        };
        store.connect(cx);
        store
    }

    /// The requests sent on this thread so far, oldest first, for tests of
    /// the window: what a press asked the service to do.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn sent_for_test() -> Vec<Request> {
        SENT.with(|sent| sent.borrow().clone())
    }

    /// A store already holding `games`, with no service behind it, for tests
    /// of the window. Requests from it fail as disconnected.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn ready(games: Vec<Game>, jobs: Vec<Job>) -> Store {
        Store {
            status: Status::Ready,
            restarting: false,
            games: games
                .iter()
                .map(|game| (game.id.clone(), game.clone()))
                .collect(),
            // Each game's default settings, as the service would give them.
            settings: games
                .iter()
                .map(|game| {
                    let platform = game.platforms.first().copied();
                    (
                        game.id.clone(),
                        GameSettings::default_for(
                            platform.unwrap_or(cubby_core::Platform::Windows),
                        ),
                    )
                })
                .collect(),
            loading: HashSet::new(),
            jobs,
            updates_check: UpdatesCheck::Idle,
            preferences: Some(Preferences::default()),
            tools: ["Gamescope", "MangoHud", "GameMode"]
                .into_iter()
                .enumerate()
                .map(|(index, name)| Tool {
                    name: name.to_owned(),
                    // Gamescope is missing, so both states show.
                    path: (index == 1).then(|| format!("/usr/bin/{}", name.to_lowercase()).into()),
                    installed: index > 0,
                })
                .collect(),
            proton_builds: vec!["GE-Proton10-25".into(), "Proton-CachyOS Latest".into()],
            // One service, with everything, as the daemon would describe
            // Epic.
            services: vec![ServiceInfo {
                source: Source::Epic,
                name: "Epic Games".into(),
                badge: "EPIC".into(),
                icon: "epic".into(),
                features: Features {
                    install: true,
                    verify: true,
                    uninstall: true,
                    add_ons: true,
                    cloud_saves: true,
                    achievements: true,
                    friends: true,
                    chat: true,
                },
                shop: None,
                sign_in: cubby_proto::SignInWay::BrowserCode,
                add_friend_by: "Name".into(),
            }],
            // Signed in, so the service shows.
            accounts: BTreeMap::from([(
                Source::Epic,
                Account {
                    id: "you".into(),
                    name: "You".into(),
                },
            )]),
            signed_out: BTreeMap::new(),
            clients: BTreeMap::new(),
            running: HashMap::new(),
            playing_ticker: None,
            // Nothing set up yet, so the card offers to.
            runners: Some(Runners {
                umu: None,
                runtime: None,
                proton: Vec::new(),
                ready: false,
                setting_up: None,
            }),
            branches: HashMap::new(),
            compatibility: HashMap::new(),
            anti_cheat: HashMap::new(),
            news: HashMap::new(),
            workshop: HashMap::new(),
            wishlists: BTreeMap::new(),
            friends: BTreeMap::new(),
            profiles: HashMap::new(),
            chats: HashMap::new(),
            unread: HashMap::new(),
            open_chat: None,
            conversations: BTreeMap::new(),
            compared: HashMap::new(),
            own_status: BTreeMap::new(),
            starting: HashMap::new(),
            saves: HashMap::new(),
            local_saves: HashMap::new(),
            syncing: HashSet::new(),
            achievements: HashMap::new(),
            waiting_page: None,
            installs: HashMap::new(),
            connection: None,
        }
    }

    /// Sets a game's achievements, for tests of the window.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_achievements_for_test(&mut self, game: GameId, state: AchievementsState) {
        self.achievements.insert(game, state);
    }

    /// A game's cloud saves, once asked for ([`Store::load_saves`]).
    pub(crate) fn saves(&self, game: &GameId) -> Option<&Saves> {
        self.saves.get(game)
    }

    /// A game's saves on this computer, once asked for.
    pub(crate) fn local_saves(&self, game: &GameId) -> Option<&LocalSavesState> {
        self.local_saves.get(game)
    }

    /// Asks where a game keeps its saves on this computer (as its Saves tab
    /// shows them, when no service syncs them). What's shown stays until
    /// the answer comes.
    pub(crate) fn refresh_local_saves(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() {
            return;
        }
        self.local_saves
            .entry(game.clone())
            .or_insert(LocalSavesState::Checking);
        let reply = self.request(Request::LocalSaves(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::LocalSaves(saves)) => LocalSavesState::Known(saves),
                    Ok(other) => {
                        LocalSavesState::Failed(format!("cubbyd answered {other:?}").into())
                    }
                    Err(err) => LocalSavesState::Failed(err.to_string().into()),
                };
                store.local_saves.insert(game, state);
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets what the window knows of a game's saves on this computer, for
    /// tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_local_saves_for_test(
        &mut self,
        game: GameId,
        saves: Option<cubby_proto::LocalSaves>,
    ) {
        self.local_saves.insert(game, LocalSavesState::Known(saves));
    }

    /// Whether `game`'s saves are syncing now.
    pub(crate) fn saves_syncing(&self, game: &GameId) -> bool {
        self.syncing.contains(game)
    }

    /// Asks where a game's cloud saves stand (installed or not: whether its
    /// service keeps them shows before installing), unless that's known or
    /// on its way. Does nothing until connected.
    pub(crate) fn load_saves(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.saves.contains_key(&game) {
            return;
        }
        self.recheck_saves(game, cx);
    }

    /// Asks again where a game's cloud saves stand, as its page opens: its
    /// service may have started keeping them since. What's shown stays until
    /// the answer comes. Does nothing until connected, or for a game whose
    /// service keeps no saves.
    pub(crate) fn recheck_saves(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none()
            || !self.features(game.source()).cloud_saves
            || !self.games.contains_key(&game)
        {
            return;
        }
        self.refresh_saves(game, cx);
    }

    /// Asks again where a game's cloud saves stand; what's shown stays
    /// until the answer comes.
    pub(crate) fn refresh_saves(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        self.saves.entry(game.clone()).or_insert(Saves::Checking);
        let reply = self.request(Request::SaveStatus(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let saves = match reply {
                    Ok(Response::SaveStatus(status)) => Saves::Known(status),
                    Ok(other) => Saves::Failed(format!("cubbyd answered {other:?}").into()),
                    Err(err) => Saves::Failed(err.to_string().into()),
                };
                store.saves.insert(game, saves);
                cx.notify();
            });
        })
        .detach();
    }

    /// Loads what a game's page shows as it opens: its settings, saves,
    /// achievements, and where it could install. Before the connection is
    /// ready (the window started on the page), once it is.
    pub(crate) fn open_page(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() {
            self.waiting_page = Some(game);
            return;
        }
        self.load_settings(game.clone(), cx);
        self.recheck_saves(game.clone(), cx);
        self.recheck_achievements(game.clone(), cx);
        self.refresh_branches(game.clone(), cx);
        self.load_compatibility(game.clone(), cx);
        self.load_anti_cheat(game.clone(), cx);
        self.load_news(game.clone(), cx);
        self.load_workshop(game.clone(), cx);
        self.prefetch_install(game, cx);
    }

    /// A service's wishlist, once known.
    pub(crate) fn wishlist(&self, source: Source) -> Option<&Vec<cubby_proto::Wished>> {
        self.wishlists.get(&source)
    }

    /// Asks each signed-in service with a shop for its wishlist.
    pub(crate) fn load_wishlists(&mut self, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() {
            return;
        }
        let sources: Vec<Source> = self
            .active_services()
            .filter(|service| service.shop.is_some())
            .map(|service| service.source)
            .collect();
        for source in sources {
            let reply = self.request(Request::Wishlist(source), cx);
            cx.spawn(async move |this, cx| {
                if let Ok(Response::Wishlist(Some(wished))) = reply.await {
                    let _ = this.update(cx, |store, cx| {
                        store.wishlists.insert(source, wished);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    /// Sets a wishlist, as an answer from the service would, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_wishlist_for_test(
        &mut self,
        source: Source,
        wished: Vec<cubby_proto::Wished>,
    ) {
        self.wishlists.insert(source, wished);
    }

    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_updates_check_for_test(&mut self, check: UpdatesCheck) {
        self.updates_check = check;
    }

    /// How a game is rated for Linux (Steam Deck, ProtonDB), once known.
    pub(crate) fn compatibility(&self, game: &GameId) -> Option<&cubby_proto::Compatibility> {
        self.compatibility.get(game)
    }

    /// Sets a game's anti-cheat, as an answer from the service would, for
    /// tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_anti_cheat_for_test(
        &mut self,
        game: GameId,
        found: Option<cubby_proto::AntiCheat>,
    ) {
        self.anti_cheat.insert(game, found);
    }

    /// A game's news, once asked.
    pub(crate) fn news(&self, game: &GameId) -> Option<&NewsState> {
        self.news.get(game)
    }

    /// Asks for a Steam game's news, as its page opens; what's shown stays
    /// until the answer comes.
    pub(crate) fn load_news(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() || game.source() != Source::Steam {
            return;
        }
        self.news.entry(game.clone()).or_insert(NewsState::Checking);
        let reply = self.request(Request::News(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::News(posts)) => NewsState::Known(posts),
                    Ok(other) => NewsState::Failed(format!("cubbyd answered {other:?}").into()),
                    Err(err) => NewsState::Failed(err.to_string().into()),
                };
                // A failure keeps news already shown.
                if !(matches!(state, NewsState::Failed(_))
                    && matches!(store.news.get(&game), Some(NewsState::Known(_))))
                {
                    store.news.insert(game, state);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets a game's news, as an answer from the service would, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_news_for_test(&mut self, game: GameId, posts: Vec<cubby_proto::NewsPost>) {
        self.news.insert(game, NewsState::Known(posts));
    }

    /// A game's Workshop, as far as known.
    pub(crate) fn workshop(&self, game: &GameId) -> Option<&WorkshopShown> {
        self.workshop.get(game)
    }

    /// Asks for a Steam game's Workshop, as its page opens: the daemon
    /// starts downloading what's missing, and says how it goes as events.
    /// What's shown stays until the answer comes.
    pub(crate) fn load_workshop(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() || game.source() != Source::Steam {
            return;
        }
        self.workshop
            .entry(game.clone())
            .or_insert(WorkshopShown::Checking);
        let reply = self.request(Request::Workshop(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::Workshop(workshop)) => WorkshopShown::Known(workshop),
                    Ok(other) => WorkshopShown::Failed(format!("cubbyd answered {other:?}").into()),
                    Err(err) => WorkshopShown::Failed(err.to_string().into()),
                };
                // A failure keeps what's already shown.
                if !(matches!(state, WorkshopShown::Failed(_))
                    && matches!(store.workshop.get(&game), Some(WorkshopShown::Known(_))))
                {
                    store.workshop.insert(game, state);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets a game's Workshop, as an answer from the service would, for
    /// tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_workshop_for_test(
        &mut self,
        game: GameId,
        workshop: Option<cubby_proto::Workshop>,
    ) {
        self.workshop.insert(game, WorkshopShown::Known(workshop));
    }

    /// A game's anti-cheat, once known; `Some(None)` where there's none.
    pub(crate) fn anti_cheat(&self, game: &GameId) -> Option<&Option<cubby_proto::AntiCheat>> {
        self.anti_cheat.get(game)
    }

    /// Asks what anti-cheat a game uses; what's shown stays until the
    /// answer comes.
    pub(crate) fn load_anti_cheat(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() || !self.games.contains_key(&game) {
            return;
        }
        let reply = self.request(Request::AntiCheat(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            if let Ok(Response::AntiCheat(found)) = reply.await {
                let _ = this.update(cx, |store, cx| {
                    store.anti_cheat.insert(game, found);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Asks how a Steam game is rated for Linux, once.
    fn load_compatibility(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if game.source() != Source::Steam
            || self.compatibility.contains_key(&game)
            || self.connection.is_none()
        {
            return;
        }
        let reply = self.request(Request::Compatibility(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            if let Ok(Response::Compatibility(found)) = reply.await {
                let _ = this.update(cx, |store, cx| {
                    store.compatibility.insert(game, found);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// A game's branches, where it has some to choose, once asked.
    pub(crate) fn branches(&self, game: &GameId) -> Option<&cubby_proto::Branches> {
        self.branches.get(game)
    }

    /// A conversation's messages, once opened.
    pub(crate) fn chat(&self, chat: &Chat) -> Option<&ChatState> {
        self.chats.get(chat)
    }

    /// How many of a conversation's messages haven't been seen.
    pub(crate) fn unread(&self, chat: &Chat) -> u32 {
        self.unread.get(chat).copied().unwrap_or(0)
    }

    /// The conversation the window shows, if any.
    pub(crate) fn open_chat_now(&self) -> Option<&Chat> {
        self.open_chat.as_ref()
    }

    /// How many messages from anyone haven't been seen.
    pub(crate) fn unread_total(&self) -> u32 {
        self.unread.values().sum()
    }

    /// Every service's recent conversations, the latest first; `None`
    /// until any service has answered.
    pub(crate) fn conversations(&self) -> Option<Vec<&cubby_proto::Conversation>> {
        if self.conversations.is_empty() {
            return None;
        }
        let mut all: Vec<&cubby_proto::Conversation> =
            self.conversations.values().flatten().collect();
        all.sort_by_key(|conversation| std::cmp::Reverse(conversation.at));
        Some(all)
    }

    /// Asks each service with friends for its recent conversations; what
    /// they say of unread messages counts here too.
    pub(crate) fn load_conversations(&mut self, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() {
            return;
        }
        for source in self.social().collect::<Vec<_>>() {
            if !self.features(source).chat {
                continue;
            }
            let reply = self.request(Request::Conversations(source), cx);
            cx.spawn(async move |this, cx| {
                if let Ok(Response::Conversations(found)) = reply.await {
                    let _ = this.update(cx, |store, cx| {
                        store.take_conversations(source, found);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    /// A service's conversations, as it said: what they say of unread
    /// messages counts here too, but for the one open.
    fn take_conversations(&mut self, source: Source, found: Vec<cubby_proto::Conversation>) {
        for conversation in &found {
            if self.open_chat.as_ref() == Some(&conversation.chat) {
                continue;
            }
            if conversation.unread > 0 {
                self.unread
                    .insert(conversation.chat.clone(), conversation.unread);
            }
        }
        self.conversations.insert(source, found);
    }

    /// Shows `chat` (or none): its messages are asked for again, and count
    /// as seen.
    pub(crate) fn open_chat(&mut self, chat: Option<Chat>, cx: &mut Context<'_, Store>) {
        self.open_chat = chat.clone();
        let Some(chat) = chat else {
            cx.notify();
            return;
        };
        self.unread.remove(&chat);
        if self.connection.is_none() {
            return;
        }
        if !matches!(self.chats.get(&chat), Some(ChatState::Known(_))) {
            self.chats.insert(chat.clone(), ChatState::Checking);
        }
        let reply = self.request(Request::Messages(chat.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::Messages(messages)) => ChatState::Known(messages),
                    Ok(other) => ChatState::Failed(format!("cubbyd answered {other:?}").into()),
                    Err(err) => ChatState::Failed(err.to_string().into()),
                };
                store.chats.insert(chat, state);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Leaves a group chat: once the service has, it's gone from the list.
    /// Where "Check for updates" stands.
    pub(crate) fn updates_check(&self) -> UpdatesCheck {
        self.updates_check
    }

    /// Asks every store now whether the installed games have updates. Ones
    /// found show on the Downloads page (or queue, if they update on their
    /// own) as the service announces them; none found, the button says so
    /// for a few seconds.
    pub(crate) fn check_updates(&mut self, cx: &mut Context<'_, Store>) {
        if self.updates_check == UpdatesCheck::Checking {
            return;
        }
        self.updates_check = UpdatesCheck::Checking;
        cx.notify();
        let reply = self.request(Request::CheckUpdates, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let found = this.update(cx, |store, cx| {
                let found = match reply {
                    Ok(_) => Some(store.has_updates()),
                    Err(err) => {
                        cx.emit(StoreEvent::Refused(err.to_string().into()));
                        None
                    }
                };
                store.updates_check = if found == Some(false) {
                    UpdatesCheck::UpToDate
                } else {
                    UpdatesCheck::Idle
                };
                cx.notify();
                found
            });
            if !matches!(found, Ok(Some(false))) {
                return;
            }
            cx.background_executor().timer(UP_TO_DATE_SHOWN).await;
            let _ = this.update(cx, |store, cx| {
                if store.updates_check == UpdatesCheck::UpToDate {
                    store.updates_check = UpdatesCheck::Idle;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether any installed game has an update waiting or under way.
    fn has_updates(&self) -> bool {
        self.games.values().any(|game| {
            matches!(&game.install, InstallState::Installed(installation) if installation.update.is_some())
        }) || self
            .jobs
            .iter()
            .any(|job| matches!(job.kind, JobKind::Update { .. }) && !job.state.is_over())
    }

    pub(crate) fn leave_chat(&self, chat: Chat, cx: &mut Context<'_, Store>) {
        let reply = self.request(Request::LeaveChat(chat.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                match reply {
                    Ok(_) => {
                        if let Some(list) = store.conversations.get_mut(&chat.source()) {
                            list.retain(|conversation| conversation.chat != chat);
                        }
                        store.chats.remove(&chat);
                        store.unread.remove(&chat);
                    }
                    Err(err) => cx.emit(StoreEvent::Refused(err.to_string().into())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Joins a friend in their game.
    pub(crate) fn join_game(&self, person: Person, cx: &mut Context<'_, Store>) {
        self.send(Request::JoinGame(person), cx);
    }

    /// Sends `text` to `chat`; it shows once the service has it.
    pub(crate) fn send_message(&self, chat: Chat, text: String, cx: &mut Context<'_, Store>) {
        self.send(Request::SendMessage { chat, text }, cx);
    }

    /// Sets a conversation, as an answer from the service would, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_chat_for_test(
        &mut self,
        chat: Chat,
        messages: Vec<cubby_proto::ChatMessage>,
    ) {
        self.chats.insert(chat, ChatState::Known(messages));
    }

    /// Sets a service's conversations, as an answer would, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_conversations_for_test(
        &mut self,
        source: Source,
        found: Vec<cubby_proto::Conversation>,
    ) {
        self.conversations.insert(source, found);
    }

    /// Asks for an installed game's branches (they ask the store).
    fn refresh_branches(&self, game: GameId, cx: &mut Context<'_, Store>) {
        let installed = self
            .games
            .get(&game)
            .is_some_and(|game| game.install.installation().is_some());
        if !installed {
            return;
        }
        let reply = self.request(Request::Branches(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            if let Ok(Response::Branches(branches)) = reply.await {
                let _ = this.update(cx, |store, cx| {
                    match branches {
                        Some(branches) => store.branches.insert(game, branches),
                        None => store.branches.remove(&game),
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Installs `game` from `branch` from now on: an update moves it there.
    pub(crate) fn choose_branch(
        &mut self,
        game: &GameId,
        branch: &str,
        cx: &mut Context<'_, Store>,
    ) {
        if let Some(branches) = self.branches.get_mut(game) {
            branches.chosen = branch.to_owned();
        }
        self.send(
            Request::ChooseBranch {
                game: game.clone(),
                branch: branch.to_owned(),
            },
            cx,
        );
        cx.notify();
    }

    /// Installs `game`'s files in `language` from now on: an update moves
    /// it there.
    pub(crate) fn choose_language(
        &mut self,
        game: &GameId,
        language: &str,
        cx: &mut Context<'_, Store>,
    ) {
        if let Some(branches) = self.branches.get_mut(game) {
            branches.language = language.to_owned();
        }
        self.send(
            Request::ChooseLanguage {
                game: game.clone(),
                language: language.to_owned(),
            },
            cx,
        );
        cx.notify();
    }

    /// Gives a beta code for `game`; the branches it opens join its list,
    /// or views hear it opened none.
    pub(crate) fn unlock_branches(&self, game: GameId, code: String, cx: &mut Context<'_, Store>) {
        let reply = self.request(
            Request::UnlockBranches {
                game: game.clone(),
                code,
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                match reply {
                    Ok(Response::Branches(Some(branches))) => {
                        store.branches.insert(game, branches);
                    }
                    Ok(_) => {}
                    Err(err) => cx.emit(StoreEvent::Refused(err.to_string().into())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets a game's branches, as an answer from the service would, for
    /// tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_branches_for_test(&mut self, game: GameId, branches: cubby_proto::Branches) {
        self.branches.insert(game, branches);
    }

    /// Asks ahead for what a game's page shows that waits on the network
    /// (its achievements, where its saves stand), once, as the pointer
    /// rests on its cover: by the time the page opens it's there.
    pub(crate) fn prefetch_page(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if !self.achievements.contains_key(&game) {
            self.recheck_achievements(game.clone(), cx);
        }
        self.load_saves(game.clone(), cx);
        self.load_compatibility(game.clone(), cx);
        if !self.anti_cheat.contains_key(&game) {
            self.load_anti_cheat(game.clone(), cx);
        }
        // What installing it takes, and its DLC: Steam's can take seconds
        // to ask, so the install dialog has them when it opens.
        self.prefetch_install(game, cx);
    }

    /// A game's achievements, once asked for.
    pub(crate) fn achievements(&self, game: &GameId) -> Option<&AchievementsState> {
        self.achievements.get(game)
    }

    /// Asks for a game's achievements and the account's progress, as its
    /// page opens or the game exits. What's shown stays until the answer
    /// comes, and stays if asking fails. Does nothing until connected, or
    /// for a game whose service has none.
    pub(crate) fn recheck_achievements(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none()
            || !self.features(game.source()).achievements
            || !self.games.contains_key(&game)
        {
            return;
        }
        self.achievements
            .entry(game.clone())
            .or_insert(AchievementsState::Checking);
        let reply = self.request(Request::Achievements(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::Achievements(list)) => AchievementsState::Known(list),
                    Ok(other) => {
                        AchievementsState::Failed(format!("cubbyd answered {other:?}").into())
                    }
                    Err(err) => AchievementsState::Failed(err.to_string().into()),
                };
                let known = matches!(
                    store.achievements.get(&game),
                    Some(AchievementsState::Known(_))
                );
                if !(known && matches!(state, AchievementsState::Failed(_))) {
                    store.achievements.insert(game, state);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts one of a game's save backups back; the change arrives as a
    /// sync's events, a refusal as a notice.
    pub(crate) fn restore_backup(&self, game: GameId, backup: String, cx: &mut Context<'_, Store>) {
        self.send(Request::RestoreBackup { game, backup }, cx);
    }

    /// Stops showing a game's save notice, at once here and for good in the
    /// service.
    pub(crate) fn dismiss_save_notice(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if let Some(Saves::Known(Some(status))) = self.saves.get_mut(&game) {
            status.notice = None;
        }
        self.send(Request::DismissSaveNotice(game), cx);
        cx.notify();
    }

    /// Where a game could install and what it takes, as far as known.
    pub(crate) fn install_prep(&self, game: &GameId) -> Option<&InstallPrep> {
        self.installs.get(game)
    }

    /// Fetches where a game not installed could go, as its page opens, so
    /// Install has it at once. Once per game until asked again.
    pub(crate) fn prefetch_install(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        // Installed or not: its add-ons, so the page knows whether to offer
        // the Add-ons tab.
        if self.games.contains_key(&game) && !self.installs.contains_key(&game) {
            self.prepare_install(game, cx);
        }
    }

    /// Asks again where a game could install (the drives' room changes),
    /// then, if they aren't known, what it takes: the service reads the
    /// build's manifest once and keeps the answer.
    pub(crate) fn prepare_install(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() || !self.features(game.source()).install {
            return;
        }
        self.installs.entry(game.clone()).or_default();
        let reply = self.request(Request::InstallOptions(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let prep = store.installs.entry(game.clone()).or_default();
                if let Ok(Response::InstallOptions(options)) = reply {
                    // Its sizes are the default build's: the first system.
                    let platforms = store
                        .games
                        .get(&game)
                        .map(|game| game.platforms.clone())
                        .unwrap_or_default();
                    let first = platforms
                        .first()
                        .copied()
                        .unwrap_or(cubby_core::Platform::Windows);
                    if let (Some(download), Some(size)) = (options.download, options.size) {
                        prep.known_sizes.insert(
                            first,
                            BuildSizes {
                                download,
                                size,
                                parts: options.parts.clone(),
                            },
                        );
                    }
                    let shown = prep.sizes_for.unwrap_or(first);
                    prep.options = Some(options);
                    prep.show_sizes(shown);
                    // Every build's, read ahead together: the dialog's
                    // choice of build shows its sizes at once.
                    for platform in platforms {
                        store.read_install_sizes(game.clone(), platform, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows what installing `game`'s build for `platform` takes: at once
    /// if it's been read, else as soon as it is.
    pub(crate) fn install_sizes_for(
        &mut self,
        game: GameId,
        platform: cubby_core::Platform,
        cx: &mut Context<'_, Store>,
    ) {
        let prep = self.installs.entry(game.clone()).or_default();
        prep.sizes_failed = None;
        prep.show_sizes(platform);
        cx.notify();
        self.read_install_sizes(game, platform, cx);
    }

    /// Reads what installing `game`'s build for `platform` takes, unless
    /// it's known or being read; shown once it comes, if that's the build
    /// chosen then.
    fn read_install_sizes(
        &mut self,
        game: GameId,
        platform: cubby_core::Platform,
        cx: &mut Context<'_, Store>,
    ) {
        let prep = self.installs.entry(game.clone()).or_default();
        if prep.known_sizes.contains_key(&platform) || !prep.asking_sizes.insert(platform) {
            return;
        }
        let reply = self.request(Request::InstallSizes(game.clone(), platform), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let prep = store.installs.entry(game).or_default();
                prep.asking_sizes.remove(&platform);
                let shown = prep.sizes_for == Some(platform);
                match reply {
                    Ok(Response::InstallSizes {
                        download,
                        size,
                        parts,
                    }) => {
                        prep.known_sizes.insert(
                            platform,
                            BuildSizes {
                                download,
                                size,
                                parts,
                            },
                        );
                        if shown {
                            prep.show_sizes(platform);
                        }
                    }
                    Ok(other) if shown => {
                        prep.sizes_failed = Some(format!("cubbyd answered {other:?}").into());
                    }
                    Err(err) if shown => prep.sizes_failed = Some(err.to_string().into()),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets what's known of a game's install, as the service would, for
    /// tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_install_for_test(
        &mut self,
        game: GameId,
        options: InstallOptions,
        cx: &mut Context<'_, Store>,
    ) {
        self.installs.insert(
            game,
            InstallPrep {
                options: Some(options),
                ..InstallPrep::default()
            },
        );
        cx.notify();
    }

    /// Syncs a game's saves now; progress arrives as events, a refusal as a
    /// notice.
    pub(crate) fn sync_saves(&self, game: GameId, cx: &mut Context<'_, Store>) {
        self.send(Request::SyncSaves(game), cx);
    }

    /// Whether `game` is running.
    pub(crate) fn is_running(&self, game: &GameId) -> bool {
        self.running.contains_key(game)
    }

    /// The games running now, and when each started.
    pub(crate) fn running_games(&self) -> impl Iterator<Item = (&GameId, std::time::Instant)> {
        self.running.iter().map(|(game, since)| (game, *since))
    }

    /// Notes `game` playing since `since`, and moves its "Playing for" on
    /// each minute while it runs.
    fn note_playing(
        &mut self,
        game: GameId,
        since: std::time::Instant,
        cx: &mut Context<'_, Store>,
    ) {
        self.running.insert(game, since);
        if self.playing_ticker.is_some() {
            return;
        }
        // "Playing for" moves on each minute while a game runs.
        self.playing_ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(30))
                    .await;
                let playing = this.update(cx, |store, cx| {
                    let playing = !store.running.is_empty();
                    if playing {
                        cx.notify();
                    } else {
                        store.playing_ticker = None;
                    }
                    playing
                });
                if !matches!(playing, Ok(true)) {
                    return;
                }
            }
        }));
    }

    /// When `game` started, if it's running.
    pub(crate) fn playing_since(&self, game: &GameId) -> Option<std::time::Instant> {
        self.running.get(game).copied()
    }

    /// Asks the service to update `game` now, queued as an update that came
    /// on its own would be; the job arrives as an event.
    pub(crate) fn update_game(&self, game: GameId, cx: &mut Context<'_, Store>) {
        self.send(Request::Update(game), cx);
    }

    /// Asks the service to stop `game`; its exit arrives as an event.
    pub(crate) fn stop(&self, game: GameId, cx: &mut Context<'_, Store>) {
        self.send(Request::Stop(game), cx);
    }

    /// What runs Windows games, once known.
    pub(crate) fn runners(&self) -> Option<&Runners> {
        self.runners.as_ref()
    }

    /// Asks the service what runs Windows games.
    pub(crate) fn refresh_runners(&self, cx: &mut Context<'_, Store>) {
        let reply = self.request(Request::Runners, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(Response::Runners(runners)) = reply.await {
                let _ = this.update(cx, |store, cx| {
                    store.runners = Some(runners);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Asks the service to set up what runs Windows games; it shows as
    /// under way at once.
    /// Asks the service to make way for a fresh Cubby (`restart.rs`).
    pub(crate) fn restart(&mut self, cx: &mut Context<'_, Store>) {
        self.send(Request::Restart, cx);
    }

    pub(crate) fn set_up_runners(&mut self, cx: &mut Context<'_, Store>) {
        if let Some(runners) = &mut self.runners {
            runners.setting_up.get_or_insert(SetupStep::Proton);
        }
        self.send(Request::SetUpRunners, cx);
        cx.notify();
    }

    /// The game services, in the sidebar's order.
    pub(crate) fn services(&self) -> &[ServiceInfo] {
        &self.services
    }

    /// What to call a source's games' service: "Epic Games"; imported
    /// games are "Imported".
    pub(crate) fn service_name(&self, source: Source) -> SharedString {
        match self.service(source) {
            Some(service) => service.name.clone().into(),
            None if source == Source::Imported => "Local".into(),
            None => source.key().to_owned().into(),
        }
    }

    /// What the window knows of a service.
    pub(crate) fn service(&self, source: Source) -> Option<&ServiceInfo> {
        self.services
            .iter()
            .find(|service| service.source == source)
    }

    /// Whether a service is in use: signed in. A service counts only
    /// then: signed out, or never signed in, nothing of it shows but games
    /// of it still installed (decision 0018).
    pub(crate) fn active(&self, source: Source) -> bool {
        self.accounts.contains_key(&source)
    }

    /// The parts of a service the user wants (Integrations, option BJ):
    /// all of them until said otherwise.
    pub(crate) fn parts(&self, source: Source) -> cubby_core::ServiceParts {
        self.preferences
            .as_ref()
            .map(|preferences| preferences.parts(source))
            .unwrap_or_default()
    }

    /// Whether a service's shop shows: signed in, it has one, and the user
    /// wants it.
    pub(crate) fn shows_shop(&self, source: Source) -> bool {
        self.active(source)
            && self.parts(source).shop
            && self
                .service(source)
                .is_some_and(|service| service.shop.is_some())
    }

    /// The services signed in, in the sidebar's order.
    pub(crate) fn active_services(&self) -> impl Iterator<Item = &ServiceInfo> + '_ {
        self.services
            .iter()
            .filter(|service| self.active(service.source))
    }

    /// What a source's games can do: nothing for imported games, which
    /// belong to no service, and only uninstalling while signed out of
    /// theirs (the rest needs the account).
    pub(crate) fn features(&self, source: Source) -> Features {
        let Some(service) = self.service(source) else {
            return Features::default();
        };
        if self.active(source) {
            Features {
                friends: service.features.friends && self.parts(source).friends,
                chat: service.features.chat && self.parts(source).friends,
                ..service.features
            }
        } else {
            Features {
                uninstall: service.features.uninstall,
                ..Features::default()
            }
        }
    }

    /// The services signed in whose friends the user wants.
    pub(crate) fn social(&self) -> impl Iterator<Item = Source> + '_ {
        self.active_services()
            .map(|service| service.source)
            .filter(|source| self.features(*source).friends)
    }

    /// Whether any service signed in has friends: else there's no people
    /// button, panel or profile.
    pub(crate) fn has_friends(&self) -> bool {
        self.social().next().is_some()
    }

    /// Every service's friends together, once any is asked for: friends
    /// most recently online first, requests newest first. `Known(None)` if
    /// signed out of all of them.
    pub(crate) fn friends(&self) -> Option<FriendsState> {
        if self.friends.is_empty() {
            return None;
        }
        let mut merged: Option<Friends> = None;
        let mut checking = false;
        let mut failed = None;
        for state in self.friends.values() {
            match state {
                FriendsState::Known(Some(friends)) => {
                    let all = merged.get_or_insert_with(|| Friends {
                        friends: Vec::new(),
                        incoming: Vec::new(),
                        outgoing: Vec::new(),
                        blocked: Vec::new(),
                    });
                    all.friends.extend(friends.friends.iter().cloned());
                    all.incoming.extend(friends.incoming.iter().cloned());
                    all.outgoing.extend(friends.outgoing.iter().cloned());
                    all.blocked.extend(friends.blocked.iter().cloned());
                }
                FriendsState::Known(None) => {}
                FriendsState::Checking => checking = true,
                FriendsState::Failed(why) => failed = Some(why.clone()),
            }
        }
        Some(match (merged, checking, failed) {
            (Some(mut all), _, _) => {
                all.friends
                    .sort_by_key(|friend| std::cmp::Reverse(friend.last_online));
                all.incoming
                    .sort_by_key(|friend| std::cmp::Reverse(friend.since));
                all.outgoing
                    .sort_by_key(|friend| std::cmp::Reverse(friend.since));
                FriendsState::Known(Some(all))
            }
            (None, true, _) => FriendsState::Checking,
            (None, false, Some(why)) => FriendsState::Failed(why),
            (None, false, None) => FriendsState::Known(None),
        })
    }

    /// Someone, from their service's list.
    pub(crate) fn friend(&self, person: &Person) -> Option<&Friend> {
        let Some(FriendsState::Known(Some(friends))) = self.friends.get(&person.source) else {
            return None;
        };
        friends
            .friends
            .iter()
            .chain(&friends.incoming)
            .chain(&friends.outgoing)
            .find(|friend| friend.id == person.id)
    }

    /// Asks each service with friends for its list: as the window connects,
    /// and again as the Friends page opens. What's shown stays until the
    /// answer comes, and stays if asking fails.
    pub(crate) fn load_friends(&mut self, cx: &mut Context<'_, Store>) {
        let sources: Vec<Source> = self.social().collect();
        for source in sources {
            self.load_friends_of(source, cx);
        }
    }

    fn load_friends_of(&mut self, source: Source, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() {
            return;
        }
        self.friends.entry(source).or_insert(FriendsState::Checking);
        let reply = self.request(Request::Friends(source), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::Friends(friends)) => FriendsState::Known(friends),
                    Ok(other) => FriendsState::Failed(format!("cubbyd answered {other:?}").into()),
                    Err(err) => FriendsState::Failed(err.to_string().into()),
                };
                let keep = matches!(state, FriendsState::Failed(_))
                    && matches!(store.friends.get(&source), Some(FriendsState::Known(_)));
                if !keep {
                    store.friends.insert(source, state);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Someone's profile, once asked for.
    pub(crate) fn profile(&self, person: &Person) -> Option<&ProfileState> {
        self.profiles.get(person)
    }

    /// Asks for someone's profile, as its page opens.
    pub(crate) fn load_profile(&mut self, person: Person, cx: &mut Context<'_, Store>) {
        if self.connection.is_none() {
            return;
        }
        self.profiles
            .entry(person.clone())
            .or_insert(ProfileState::Checking);
        let reply = self.request(Request::Profile(person.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::Profile(profile)) => ProfileState::Known(profile),
                    Ok(other) => ProfileState::Failed(format!("cubbyd answered {other:?}").into()),
                    Err(err) => ProfileState::Failed(err.to_string().into()),
                };
                let keep = matches!(state, ProfileState::Failed(_))
                    && matches!(store.profiles.get(&person), Some(ProfileState::Known(_)));
                if !keep {
                    store.profiles.insert(person, state);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The user's status, as the services show it: the first service with
    /// friends that has said. One status is set on all of them
    /// ([`Store::set_status`]), so they agree once each has confirmed.
    /// The user's status (option CW: one for every service with friends,
    /// set on each): the first service's, shown as connected while any is.
    pub(crate) fn own_status(&self) -> Option<cubby_proto::OwnStatus> {
        let mut statuses = self
            .social()
            .filter_map(|source| self.own_status.get(&source).copied());
        let first = statuses.next()?;
        let connected = first.connected || statuses.any(|status| status.connected);
        Some(cubby_proto::OwnStatus { connected, ..first })
    }

    /// The services with friends the user is signed in to, in the
    /// sidebar's order.
    pub(crate) fn social_accounts(&self) -> Vec<(Source, Account)> {
        self.social()
            .filter_map(|source| Some((source, self.accounts.get(&source)?.clone())))
            .collect()
    }

    /// Asks each service with friends for the user's status.
    fn load_own_status(&self, cx: &mut Context<'_, Store>) {
        for source in self.social() {
            let reply = self.request(Request::OwnStatus(source), cx);
            cx.spawn(async move |this, cx| {
                if let Ok(Response::OwnStatus(status)) = reply.await {
                    let _ = this.update(cx, |store, cx| {
                        store.own_status.insert(source, status);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    /// Shows the user as `status` on every service with friends; it changes
    /// as each confirms.
    pub(crate) fn set_status(&self, status: cubby_proto::Status, cx: &mut Context<'_, Store>) {
        for source in self.social() {
            self.send(Request::SetStatus { source, status }, cx);
        }
    }

    /// A game's achievements compared with `person`'s, once asked for.
    pub(crate) fn compared(&self, person: &Person, set: &str) -> Option<&ComparedState> {
        self.compared.get(&(person.clone(), set.to_owned()))
    }

    /// Asks for a game's achievements compared with `person`'s.
    pub(crate) fn load_compared(
        &mut self,
        person: Person,
        achievement_set: String,
        cx: &mut Context<'_, Store>,
    ) {
        if self.connection.is_none() {
            return;
        }
        let key = (person.clone(), achievement_set.clone());
        self.compared
            .entry(key.clone())
            .or_insert(ComparedState::Checking);
        let reply = self.request(
            Request::CompareAchievements {
                person,
                achievement_set,
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                let state = match reply {
                    Ok(Response::Compared(compared)) => ComparedState::Known(compared),
                    Ok(other) => ComparedState::Failed(format!("cubbyd answered {other:?}").into()),
                    Err(err) => ComparedState::Failed(err.to_string().into()),
                };
                store.compared.insert(key, state);
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets a comparison, for tests of the window.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_compared_for_test(
        &mut self,
        person: Person,
        set: String,
        compared: cubby_proto::Compared,
    ) {
        self.compared
            .insert((person, set), ComparedState::Known(compared));
    }

    /// Sets a service's friends list, for tests of the window.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_friends_for_test(&mut self, source: Source, friends: Option<Friends>) {
        self.friends.insert(source, FriendsState::Known(friends));
    }

    /// Sets a profile, for tests of the window.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_profile_for_test(&mut self, person: Person, profile: FriendProfile) {
        self.profiles.insert(person, ProfileState::Known(profile));
    }

    /// Sets the services, for tests of the window.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_services_for_test(&mut self, services: Vec<ServiceInfo>) {
        self.services = services;
    }

    /// Applies an event as if the service had sent it, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn apply_for_test(&mut self, event: Event, cx: &mut Context<'_, Store>) {
        self.apply(event, cx);
    }

    /// Sets what the window knows of a game's saves, as an answer from the
    /// service would, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn set_saves_for_test(
        &mut self,
        game: GameId,
        saves: Saves,
        cx: &mut Context<'_, Store>,
    ) {
        self.saves.insert(game, saves);
        cx.notify();
    }

    /// How far `game` has got toward starting, while it's getting ready.
    pub(crate) fn starting(&self, game: &GameId) -> Option<&Starting> {
        self.starting.get(game)
    }

    /// The account signed in on a service, if any.
    pub(crate) fn account(&self, source: Source) -> Option<&Account> {
        self.accounts.get(&source)
    }

    /// Why a service signed out without being asked, until signed in again.
    pub(crate) fn signed_out(&self, source: Source) -> Option<&str> {
        self.signed_out.get(&source).map(String::as_str)
    }

    /// The services that signed out without being asked, and why.
    pub(crate) fn signed_out_all(&self) -> impl Iterator<Item = (Source, &str)> {
        self.signed_out
            .iter()
            .map(|(source, why)| (*source, why.as_str()))
    }

    /// Who a service's own client (Steam's, hidden) is signed in as.
    pub(crate) fn client_account(&self, source: Source) -> Option<&cubby_proto::ClientAccount> {
        self.clients.get(&source)
    }

    /// Shows a service's own client to be signed in to.
    pub(crate) fn sign_in_client(&self, source: Source, cx: &mut Context<'_, Store>) {
        self.send(Request::SignInClient(source), cx);
    }

    /// Keeps what the service said of its account.
    fn set_account(&mut self, source: Source, state: cubby_proto::AccountState) {
        match state.account {
            Some(account) => self.accounts.insert(source, account),
            None => self.accounts.remove(&source),
        };
        match state.signed_out {
            Some(why) => self.signed_out.insert(source, why),
            None => self.signed_out.remove(&source),
        };
        match state.client {
            Some(client) => self.clients.insert(source, client),
            None => self.clients.remove(&source),
        };
    }

    /// Signs out of a service; the account goes when the service's event
    /// arrives.
    pub(crate) fn sign_out(&self, source: Source, cx: &mut Context<'_, Store>) {
        self.send(Request::SignOut(source), cx);
    }

    pub(crate) fn status(&self) -> &Status {
        &self.status
    }

    /// Every game, sorted by title.
    /// The library as shown: every game but those of a service whose games
    /// the user left out (Integrations, option BJ).
    pub(crate) fn games(&self) -> Vec<&Game> {
        let mut games: Vec<&Game> = self
            .games
            .values()
            .filter(|game| self.parts(game.id.source()).games)
            .collect();
        games.sort_by_cached_key(|game| game.title.to_lowercase());
        games
    }

    pub(crate) fn game(&self, id: &GameId) -> Option<&Game> {
        self.games.get(id)
    }

    /// The download queue, in order: jobs still to do first, then finished
    /// and failed ones.
    pub(crate) fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    /// The user's preferences, once loaded.
    /// Takes the preferences as they are now, and what they change at once:
    /// whether anything is blurred (Skaera's switch), every window redrawn.
    fn preferences_changed(&mut self, preferences: Preferences, cx: &mut Context<'_, Store>) {
        skaera::widgets::style::allow_blur(preferences.blur);
        self.preferences = Some(preferences);
        cx.refresh_windows();
    }

    pub(crate) fn preferences(&self) -> Option<&Preferences> {
        self.preferences.as_ref()
    }

    /// The tools that run alongside games.
    pub(crate) fn tools(&self) -> &[Tool] {
        &self.tools
    }

    /// Whether the tool called `name` can be had on this computer: the
    /// service names those that can.
    pub(crate) fn offers_tool(&self, name: &str) -> bool {
        self.tools.is_empty() || self.tools.iter().any(|tool| tool.name == name)
    }

    /// Takes the tool called `name` away, as on a computer it isn't made for.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn drop_tool_for_test(&mut self, name: &str) {
        self.tools.retain(|tool| tool.name != name);
    }

    /// The Proton builds installed, newest first.
    pub(crate) fn proton_builds(&self) -> &[String] {
        &self.proton_builds
    }

    /// Asks the service again which Proton builds are installed.
    fn refresh_proton_builds(&self, cx: &mut Context<'_, Store>) {
        let reply = self.request(Request::ProtonBuilds, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(Response::ProtonBuilds(builds)) = reply.await {
                let _ = this.update(cx, |store, cx| {
                    store.proton_builds = builds;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Asks the service to replace the preferences. The change shows when
    /// its event arrives.
    pub(crate) fn set_preferences(&self, preferences: Preferences, cx: &mut Context<'_, Store>) {
        self.send(Request::SetPreferences(preferences), cx);
    }

    /// How many jobs are still to do (running, waiting or paused).
    pub(crate) fn jobs_to_do(&self) -> usize {
        self.jobs.iter().filter(|job| !job.state.is_over()).count()
    }

    /// The job to show as "now": the first one running, or failing that the
    /// first paused one.
    pub(crate) fn current_job(&self) -> Option<&Job> {
        let first = |wanted: fn(&JobState) -> bool| self.jobs.iter().find(|job| wanted(&job.state));
        first(|state| matches!(state, JobState::Running(_)))
            .or_else(|| first(|state| matches!(state, JobState::Paused(_))))
    }

    /// The unfinished job acting on `game`, if any.
    pub(crate) fn job_for(&self, game: &GameId) -> Option<&Job> {
        self.jobs
            .iter()
            .find(|job| !job.state.is_over() && job.kind.game() == Some(game))
    }

    /// A game's launch settings, once loaded with [`Store::load_settings`].
    pub(crate) fn settings(&self, id: &GameId) -> Option<&GameSettings> {
        self.settings.get(id)
    }

    /// Connects (again), loads the library and follows events until the
    /// connection closes.
    pub(crate) fn connect(&mut self, cx: &mut Context<'_, Store>) {
        self.status = Status::Connecting;
        self.connection = None;
        cx.notify();
        let Some(socket) = cubby_proto::socket_path() else {
            self.fail(
                "XDG_RUNTIME_DIR isn't set, so Cubby can't find its service",
                cx,
            );
            return;
        };
        let opening = cx.background_spawn(async move { Connection::open(&socket) });
        cx.spawn(async move |this, cx| {
            let Opened {
                connection,
                events,
                daemon,
            } = match opening.await {
                Ok(opened) => opened,
                Err(message) => {
                    let _ = this.update(cx, |store, cx| store.fail(message, cx));
                    return;
                }
            };
            eprintln!("cubby: connected to {daemon}");
            // Subscribe before loading, so nothing between the two is missed.
            // Events queued meanwhile replay on top of the loaded library;
            // each carries a whole value, so replaying them in order ends at
            // the latest state.
            let loaded = async {
                let failed = |err: RequestError| err.to_string();
                connection
                    .request(Request::Subscribe)
                    .await
                    .map_err(failed)?;
                let games = match connection.request(Request::Library).await.map_err(failed)? {
                    Response::Library(games) => games,
                    other => return Err(format!("cubbyd answered Library with {other:?}")),
                };
                let jobs = match connection.request(Request::Jobs).await.map_err(failed)? {
                    Response::Jobs(jobs) => jobs,
                    other => return Err(format!("cubbyd answered Jobs with {other:?}")),
                };
                // Games already playing as the window opens.
                let playing = match connection.request(Request::Playing).await.map_err(failed)? {
                    Response::Playing(playing) => playing,
                    other => return Err(format!("cubbyd answered Playing with {other:?}")),
                };
                let preferences = match connection
                    .request(Request::Preferences)
                    .await
                    .map_err(failed)?
                {
                    Response::Preferences(preferences) => preferences,
                    other => return Err(format!("cubbyd answered Preferences with {other:?}")),
                };
                let tools = match connection.request(Request::Tools).await.map_err(failed)? {
                    Response::Tools(tools) => tools,
                    other => return Err(format!("cubbyd answered Tools with {other:?}")),
                };
                let proton_builds = match connection
                    .request(Request::ProtonBuilds)
                    .await
                    .map_err(failed)?
                {
                    Response::ProtonBuilds(builds) => builds,
                    other => return Err(format!("cubbyd answered ProtonBuilds with {other:?}")),
                };
                let services = match connection
                    .request(Request::Services)
                    .await
                    .map_err(failed)?
                {
                    Response::Services(services) => services,
                    other => return Err(format!("cubbyd answered Services with {other:?}")),
                };
                let mut accounts = BTreeMap::new();
                for service in &services {
                    match connection
                        .request(Request::Account(service.source))
                        .await
                        .map_err(failed)?
                    {
                        Response::Account(state) => {
                            accounts.insert(service.source, state);
                        }
                        other => return Err(format!("cubbyd answered Account with {other:?}")),
                    }
                }
                Ok(Loaded {
                    games,
                    jobs,
                    playing,
                    preferences,
                    tools,
                    services,
                    accounts,
                    proton_builds,
                })
            };
            let loaded: Result<Loaded, String> = loaded.await;
            let ready = this.update(cx, |store, cx| match loaded {
                Ok(Loaded {
                    games,
                    jobs,
                    playing,
                    preferences,
                    tools,
                    services,
                    accounts,
                    proton_builds,
                }) => {
                    store.services = services;
                    store.accounts.clear();
                    store.signed_out.clear();
                    store.clients.clear();
                    for (source, state) in accounts {
                        store.set_account(source, state);
                    }
                    store.proton_builds = proton_builds;
                    store.jobs = jobs;
                    store.preferences_changed(preferences, cx);
                    store.tools = tools;
                    store.games = games
                        .into_iter()
                        .map(|game| (game.id.clone(), game))
                        .collect();
                    store.connection = Some(connection);
                    store.status = Status::Ready;
                    let now = std::time::Instant::now();
                    for (game, lasted) in playing {
                        let since = now.checked_sub(lasted).unwrap_or(now);
                        store.note_playing(game, since, cx);
                    }
                    store.refresh_runners(cx);
                    store.load_own_status(cx);
                    // Loaded now and kept current by the service's events,
                    // so the Friends page and its chats open on them at
                    // once.
                    store.load_friends(cx);
                    store.load_conversations(cx);
                    if let Some(game) = store.waiting_page.take() {
                        store.open_page(game, cx);
                    }
                    cx.notify();
                    true
                }
                Err(message) => {
                    store.fail(message, cx);
                    false
                }
            });
            if !matches!(ready, Ok(true)) {
                return;
            }
            while let Ok(event) = events.recv().await {
                if this.update(cx, |store, cx| store.apply(event, cx)).is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |store, cx| {
                store.fail("The connection to cubbyd closed", cx)
            });
        })
        .detach();
    }

    /// Sends `request`; the task resolves with the reply. For actions whose
    /// result the view reports itself (Play's "can't launch yet").
    pub(crate) fn request(
        &self,
        request: Request,
        cx: &mut Context<'_, Store>,
    ) -> Task<Result<Response, RequestError>> {
        #[cfg(all(test, feature = "ui-tests"))]
        SENT.with(|sent| sent.borrow_mut().push(request.clone()));
        match &self.connection {
            Some(connection) => cx.background_spawn(connection.request(request)),
            None => Task::ready(Err(RequestError::Disconnected)),
        }
    }

    /// Asks the service to mark or unmark a favourite. The change shows when
    /// the service's event arrives.
    pub(crate) fn set_favourite(&self, game: GameId, favourite: bool, cx: &mut Context<'_, Store>) {
        self.send(Request::SetFavourite { game, favourite }, cx);
    }

    /// Asks the service to replace a game's settings. The change shows when
    /// the service's event arrives.
    pub(crate) fn set_settings(
        &self,
        game: GameId,
        settings: GameSettings,
        cx: &mut Context<'_, Store>,
    ) {
        self.send(Request::SetSettings(game, settings), cx);
    }

    /// Fetches a game's settings if they aren't held or on their way.
    /// Does nothing until connected; call it again once the store is ready.
    pub(crate) fn load_settings(&mut self, game: GameId, cx: &mut Context<'_, Store>) {
        if self.connection.is_none()
            || self.settings.contains_key(&game)
            || !self.loading.insert(game.clone())
        {
            return;
        }
        let reply = self.request(Request::Settings(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |store, cx| {
                store.loading.remove(&game);
                if let Ok(Response::Settings(settings)) = reply {
                    // An event may have brought newer settings meanwhile.
                    store.settings.entry(game).or_insert(settings);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Pauses a job; the change shows when the service's event arrives.
    pub(crate) fn pause(&self, job: JobId, cx: &mut Context<'_, Store>) {
        self.send(Request::Pause(job), cx);
    }

    /// Resumes a paused or failed job.
    pub(crate) fn resume(&self, job: JobId, cx: &mut Context<'_, Store>) {
        self.send(Request::Resume(job), cx);
    }

    /// Cancels a job, or clears a finished one from the list.
    pub(crate) fn cancel(&self, job: JobId, cx: &mut Context<'_, Store>) {
        self.send(Request::Cancel(job), cx);
    }

    /// Moves a job to just before `before`, or to the end of the queue.
    pub(crate) fn reorder(&self, job: JobId, before: Option<JobId>, cx: &mut Context<'_, Store>) {
        self.send(Request::Reorder { job, before }, cx);
    }

    /// Sends a request whose success shows as an event. If the service
    /// refuses it, views hear why ([`StoreEvent::Refused`]).
    pub(crate) fn send(&self, request: Request, cx: &mut Context<'_, Store>) {
        let reply = self.request(request, cx);
        cx.spawn(async move |this, cx| {
            if let Err(err) = reply.await {
                let _ = this.update(cx, |_, cx| {
                    cx.emit(StoreEvent::Refused(err.to_string().into()));
                });
            }
        })
        .detach();
    }

    fn apply(&mut self, event: Event, cx: &mut Context<'_, Store>) {
        match event {
            Event::Show { what, token } => cx.emit(StoreEvent::Show(what, token)),
            Event::Restarting => self.relaunch(cx),
            Event::GameChanged(game) => {
                // Installed or removed: where its saves stand has changed.
                let installed = |game: &Game| game.install.installation().is_some();
                let moved = self
                    .games
                    .get(&game.id)
                    .is_some_and(|held| installed(held) != installed(&game));
                if moved && self.saves.contains_key(&game.id) {
                    self.refresh_saves(game.id.clone(), cx);
                }
                self.games.insert(game.id.clone(), *game);
            }
            Event::GameRemoved(id) => {
                self.games.remove(&id);
                self.settings.remove(&id);
            }
            Event::SettingsChanged(id, settings) => {
                self.settings.insert(id, settings);
            }
            Event::JobChanged(job) => match self.jobs.iter_mut().find(|j| j.id == job.id) {
                Some(held) => *held = job,
                None => self.jobs.push(job),
            },
            Event::JobRemoved(id) => self.jobs.retain(|job| job.id != id),
            Event::JobOrder(order) => {
                self.jobs.sort_by_key(|job| {
                    order
                        .iter()
                        .position(|id| *id == job.id)
                        .unwrap_or(usize::MAX)
                });
            }
            Event::PreferencesChanged(preferences) => self.preferences_changed(preferences, cx),
            Event::SignIn(source, step) => cx.emit(StoreEvent::SignIn(source, step)),
            Event::AccountChanged(source, state) => {
                let was_signed_in = self.accounts.contains_key(&source);
                self.set_account(source, state);
                if was_signed_in && !self.accounts.contains_key(&source) {
                    self.friends.remove(&source);
                    self.own_status.remove(&source);
                    cx.emit(StoreEvent::SignedOut(source));
                }
                // Signed in after the window connected: its friends, chats
                // and wishlist load as the others' did then.
                if !was_signed_in && self.social().any(|social| social == source) {
                    self.load_friends_of(source, cx);
                    self.load_conversations(cx);
                }
                if !was_signed_in && self.accounts.contains_key(&source) {
                    self.load_wishlists(cx);
                }
            }
            Event::GameStarting {
                game,
                progress,
                log,
            } => {
                self.starting.insert(game, Starting { progress, log });
            }
            Event::GameStarted(game) => {
                self.starting.remove(&game);
                self.note_playing(game, std::time::Instant::now(), cx);
            }
            Event::GameExited { game, note, .. } => {
                if let Some(note) = note {
                    cx.emit(StoreEvent::Refused(note.into()));
                }
                self.running.remove(&game);
                // Playing may have unlocked some.
                if self.achievements.contains_key(&game) {
                    self.recheck_achievements(game.clone(), cx);
                }
                // umu may have fetched a Proton build for it, and the
                // runtime.
                self.refresh_proton_builds(cx);
                self.refresh_runners(cx);
                // Gone before it started: say so, and where to look.
                if let Some(starting) = self.starting.remove(&game) {
                    let title = self
                        .games
                        .get(&game)
                        .map_or_else(|| game.to_string(), |game| game.title.clone());
                    cx.emit(StoreEvent::Refused(
                        format!(
                            "{title} closed before it started. Its log is {}",
                            starting.log.display()
                        )
                        .into(),
                    ));
                }
            }
            Event::OwnStatusChanged(source, status) => {
                self.own_status.insert(source, status);
                // Connected, the service knows the user's picture: asked
                // again if it was missing.
                if status.connected
                    && let Some(account) = self.accounts.get(&source)
                {
                    let me = Person {
                        source,
                        id: account.id.clone(),
                    };
                    let missing = match self.profiles.get(&me) {
                        Some(ProfileState::Known(profile)) => profile.picture.is_none(),
                        Some(ProfileState::Checking) => false,
                        _ => true,
                    };
                    if missing {
                        self.load_profile(me, cx);
                    }
                }
            }
            Event::Message { chat, message } => {
                if let Some(ChatState::Known(messages)) = self.chats.get_mut(&chat)
                    && !messages
                        .iter()
                        .rev()
                        .take(5)
                        .any(|known| same_message(known, &message))
                {
                    messages.push(message.clone());
                }
                // The conversation comes to the top of the list, saying it.
                let list = self.conversations.entry(chat.source()).or_default();
                match list.iter_mut().find(|known| known.chat == chat) {
                    Some(known) => {
                        known.last = Some(message.clone());
                        known.at = message.at;
                    }
                    None => {
                        let name = match &chat {
                            Chat::Friend(person) => self
                                .friends
                                .get(&person.source)
                                .and_then(|state| match state {
                                    FriendsState::Known(Some(friends)) => friends
                                        .friends
                                        .iter()
                                        .find(|friend| friend.id == person.id)
                                        .map(|friend| friend.name.clone()),
                                    _ => None,
                                })
                                .unwrap_or_else(|| person.id.clone()),
                            Chat::Group { .. } => "Group chat".to_owned(),
                        };
                        list.push(cubby_proto::Conversation {
                            chat: chat.clone(),
                            name,
                            last: Some(message.clone()),
                            at: message.at,
                            unread: 0,
                            members_on: None,
                            members: Vec::new(),
                        });
                    }
                }
                if !message.mine && self.open_chat.as_ref() != Some(&chat) {
                    *self.unread.entry(chat).or_default() += 1;
                }
            }
            Event::PresenceChanged { person, presence } => {
                if let Some(FriendsState::Known(Some(friends))) =
                    self.friends.get_mut(&person.source)
                {
                    for friend in friends
                        .friends
                        .iter_mut()
                        .filter(|friend| friend.id == person.id)
                    {
                        friend.presence = presence.clone();
                    }
                }
            }
            Event::FriendsChanged(source) => {
                if self.friends.contains_key(&source) {
                    self.load_friends_of(source, cx);
                }
            }
            Event::RunnerSetup(setup) => match setup {
                RunnerSetup::Step(step) => {
                    if let Some(runners) = &mut self.runners {
                        runners.setting_up = Some(step);
                    }
                }
                RunnerSetup::Done => {
                    self.refresh_runners(cx);
                    self.refresh_proton_builds(cx);
                }
                RunnerSetup::Failed(problem) => {
                    if let Some(runners) = &mut self.runners {
                        runners.setting_up = None;
                    }
                    self.refresh_runners(cx);
                    cx.emit(StoreEvent::Refused(
                        format!("Couldn't set up Proton: {problem}").into(),
                    ));
                }
            },
            // A fresh look found the saves stand otherwise than first said.
            Event::SaveStatusChanged { game, status } => {
                self.saves.insert(game, Saves::Known(status));
            }
            // Fresher than the kept answers the window was given.
            Event::ProfileChanged { person, profile } => {
                self.profiles.insert(person, ProfileState::Known(profile));
            }
            Event::ConversationsChanged {
                source,
                conversations,
            } => self.take_conversations(source, conversations),
            Event::MessagesChanged { chat, messages } => {
                self.chats.insert(chat, ChatState::Known(messages));
            }
            Event::AchievementsChanged { game, achievements } => {
                self.achievements
                    .insert(game, AchievementsState::Known(achievements));
            }
            Event::ComparedChanged {
                person,
                achievement_set,
                compared,
            } => {
                self.compared
                    .insert((person, achievement_set), ComparedState::Known(compared));
            }
            // A Workshop item downloaded, or started to.
            Event::WorkshopChanged { game, workshop } => {
                self.workshop
                    .insert(game, WorkshopShown::Known(Some(workshop)));
            }
            Event::SavesSyncing { game, syncing } => {
                if syncing {
                    self.syncing.insert(game);
                } else {
                    self.syncing.remove(&game);
                    if self.local_saves.contains_key(&game) {
                        self.refresh_local_saves(game.clone(), cx);
                    }
                    if self.saves.contains_key(&game) {
                        self.refresh_saves(game, cx);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Adds `game`'s launcher to the desktop's app grid, or (`add` false)
    /// takes it away (decision 0025). The game's page shows the change as
    /// the service's event arrives.
    pub(crate) fn app_grid(&mut self, game: GameId, add: bool, cx: &mut Context<'_, Store>) {
        if !add {
            self.send(
                Request::AppGridChanged {
                    game,
                    launcher: None,
                },
                cx,
            );
            return;
        }
        let title = self
            .game(&game)
            .map_or_else(|| game.to_string(), |game| game.title.clone());
        let reply = self.request(Request::AppGridLauncher(game.clone()), cx);
        cx.spawn(async move |this, cx| {
            let launcher = match reply.await {
                Ok(Response::AppGridLauncher(launcher)) => launcher,
                Ok(_) => return,
                Err(err) => {
                    let _ = this.update(cx, |_, cx| {
                        cx.emit(StoreEvent::Refused(
                            format!("Couldn't add {title} to the app grid: {err}").into(),
                        ));
                    });
                    return;
                }
            };
            let class = launcher.class.clone();
            let added = cx.background_spawn(crate::app_grid::add(launcher)).await;
            let _ = this.update(cx, |store, cx| match added {
                Ok(true) => store.send(
                    Request::AppGridChanged {
                        game,
                        launcher: Some(class),
                    },
                    cx,
                ),
                // The user said no.
                Ok(false) => {}
                Err(err) => cx.emit(StoreEvent::Refused(
                    format!("Couldn't add {title} to the app grid: {err}").into(),
                )),
            });
        })
        .detach();
    }

    /// The service is stopping for a restart: once it's gone, a new Cubby
    /// starts and this window closes. If that can't happen, this one stays
    /// and reconnects, which starts a service again here.
    fn relaunch(&mut self, cx: &mut Context<'_, Store>) {
        let Some(socket) = cubby_proto::socket_path() else {
            return;
        };
        self.restarting = true;
        let relaunched = cx.background_spawn(crate::restart::relaunch(socket));
        cx.spawn(async move |this, cx| match relaunched.await {
            Ok(()) => {
                let _ = cx.update(|cx| cx.quit());
            }
            Err(err) => {
                let _ = this.update(cx, |store, cx| {
                    store.restarting = false;
                    cx.emit(StoreEvent::Refused(
                        format!("Cubby couldn't restart: {err}").into(),
                    ));
                    store.connect(cx);
                });
            }
        })
        .detach();
    }

    fn fail(&mut self, message: impl Into<SharedString>, cx: &mut Context<'_, Store>) {
        // Stopping for a restart: the next Cubby takes over.
        if self.restarting {
            return;
        }
        // Without the service there is no current library to show; keeping
        // the old one would show counts nobody can vouch for.
        self.games.clear();
        self.settings.clear();
        self.loading.clear();
        self.jobs.clear();
        self.preferences = None;
        self.accounts.clear();
        self.signed_out.clear();
        self.clients.clear();
        self.running.clear();
        self.friends.clear();
        self.profiles.clear();
        self.compared.clear();
        self.own_status.clear();
        self.starting.clear();
        self.saves.clear();
        self.local_saves.clear();
        self.syncing.clear();
        self.installs.clear();
        self.conversations.clear();
        self.chats.clear();
        self.unread.clear();
        self.connection = None;
        self.status = Status::Failed(message.into());
        cx.notify();
        // Tried again by itself in a moment (which starts cubbyd if it
        // isn't running), and again while it fails; Try again doesn't wait.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RETRY_AFTER).await;
            let _ = this.update(cx, |store, cx| {
                if matches!(store.status, Status::Failed(_)) {
                    store.connect(cx);
                }
            });
        })
        .detach();
    }
}
