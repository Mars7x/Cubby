//! The Steam client Cubby runs hidden inside its Flatpak (decision 0023).
//! Games Cubby installed attach to it for Steam's API (ownership, DRM,
//! achievements, online play), while Cubby still starts them itself, with
//! the Proton build the user chose. `launcher` gets and runs the client,
//! which keeps itself up to date in Cubby's own folder.
//!
//! Cubby starts it, hidden, for the first such game, and quits it a while
//! after the last one exits, and when the daemon stops. It shows itself only
//! to be signed in to, once. Inside Cubby's sandbox only Cubby can start it,
//! so a client running there is always Cubby's to quit, whichever daemon
//! started it.

use super::launcher;
use crate::Service;
use cubby_core::{GameId, Source};
use cubby_proto::{Account, ClientAccount, Error, ErrorKind, Response, StartStep};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Where the client logs its cloud syncs, in its folder.
const CLOUD_LOG: &str = "logs/cloud_log.txt";
/// How it's started: hidden, without its friends and chat windows.
/// `-no-cef-sandbox`: its web views can't make a sandbox inside Flatpak's,
/// as for com.valvesoftware.Steam.
const HIDDEN: [&str; 4] = ["-no-cef-sandbox", "-silent", "-nofriendsui", "-nochatui"];
/// How long to wait for it to be signed in: long enough for a first start
/// (it downloads itself) and for the user to sign in.
const SIGN_IN_WITHIN: Duration = Duration::from_secs(10 * 60);
/// Not signed in after this long: it's asking the user to.
const ASKING_AFTER: Duration = Duration::from_secs(15);
/// How long it stays after the last game exits, for one started soon after.
const LINGER: Duration = Duration::from_secs(60);
/// How long it may take to quit once told to.
const SHUTDOWN_WITHIN: Duration = Duration::from_secs(30);
/// How long it may take to bring a game's saves down when asked.
const SYNC_DOWN_WITHIN: Duration = Duration::from_secs(30);
/// How often Steam Cloud is asked whether the client's upload is in, while
/// a game's exit waits for it.
const CLOUD_ASK_EVERY: Duration = Duration::from_secs(1);
/// Where individual accounts' SteamIDs start (`[U:1:0]`).
const INDIVIDUAL: u64 = 76_561_197_960_265_728;

/// What Cubby keeps of the hidden client while the daemon runs.
#[derive(Debug, Default)]
pub(crate) struct HiddenSteam(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    /// The games running beside it, or getting ready to.
    games: HashSet<GameId>,
    /// Counts each time the last game exits, so a later start cancels the
    /// quit an earlier exit planned.
    quitting: u64,
    /// It's being told to quit now: a game starting waits until it has,
    /// then starts it afresh.
    shutting_down: bool,
    /// Being signed in to (`sign_in_hidden_steam`): starting, then its
    /// window open.
    signing_in: Option<ClientAccount>,
    /// Where its cloud log stood as each game started: what it logs after,
    /// for that run.
    cloud_log_from: HashMap<GameId, u64>,
    /// Each game's change number in Steam Cloud as it started.
    cloud_change_from: HashMap<GameId, u64>,
    /// The change number Steam Cloud last gave as the game exited, and
    /// when it was asked.
    cloud_change_seen: HashMap<GameId, (u64, Instant)>,
}

/// The client's folder (`$XDG_DATA_HOME/Steam`), where it's kept.
fn root() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|data| data.is_absolute())
        .map(|data| data.join("Steam"))
}

/// Whether the hidden client can run: in Cubby's Flatpak (tests have none).
pub(crate) fn available() -> bool {
    launcher::available()
}

impl Service {
    fn hidden_steam(&self) -> std::sync::MutexGuard<'_, State> {
        self.services
            .steam
            .hidden
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    /// Readies the hidden client for `game`: starts it if it isn't running
    /// and waits until it's signed in, telling the start card (`report`).
    /// Its folder, for Proton to be pointed at.
    pub(crate) fn ready_hidden_steam(
        &self,
        game: &GameId,
        report: &mut dyn FnMut(StartStep),
    ) -> Result<PathBuf, Error> {
        let root =
            root().ok_or_else(|| Error::new(ErrorKind::Internal, "XDG_DATA_HOME isn’t set"))?;
        let log = root.join("logs/connection_log.txt");
        self.wait_shut_down();
        if another_steam(&root) {
            return Err(Error::new(
                ErrorKind::WrongState,
                format!(
                    "Close Steam first. Another Steam app seems to be open: Steam’s port \
                     {STEAM_PORT} is in use. Steam games can’t start from Cubby beside it."
                ),
            ));
        }
        self.show_workshop_folder(game, &root);
        let cloud_from = log_length(&root.join(CLOUD_LOG));
        {
            // Counted from now, so a failed start releases it (the game's
            // exit, `launch_with`), and a quit planned for when the last
            // game exited is off.
            let mut state = self.hidden_steam();
            state.games.insert(game.clone());
            state.quitting += 1;
            state.cloud_log_from.insert(game.clone(), cloud_from);
            state.cloud_change_from.remove(game);
            state.cloud_change_seen.remove(game);
        }
        self.note_cloud_change_number(game);
        // What the log says from now on, before Steam starts writing it.
        let from = log_length(&log);
        if !running() {
            report(StartStep::Steam);
            start(&self.steam_client_log()?)?;
        } else if client_signed_in(&read_from(&log, 0)) {
            self.check_hidden_steam_account()?;
            return Ok(root);
        } else if replaced(&read_from(&log, 0)) {
            // Remote Play may be off, leaving its port free. Do not
            // interrupt another game to restart a displaced client.
            {
                let mut state = self.hidden_steam();
                if state.games.len() > 1 || state.shutting_down {
                    return Err(other_client());
                }
                state.shutting_down = true;
            }
            quit();
            self.hidden_steam().shutting_down = false;
            return Err(other_client());
        } else {
            report(StartStep::Steam);
        }
        wait_signed_in(&log, from, report, &mut || {}, &|| self.start_stopped(game))?;
        // Signed in just now, perhaps to another account than before.
        self.account_changed(Source::Steam);
        self.check_hidden_steam_account()?;
        Ok(root)
    }

    /// Whether the client has finished its sync as `game` exited, this run:
    /// its saves are in the cloud, or were there already. Steam Cloud
    /// says so on Cubby's own connection once the game's change number has
    /// moved; the client's cloud log says so too, and alone when nothing
    /// new was sent (the number stays).
    pub(crate) fn hidden_steam_synced_on_exit(&self, game: &GameId) -> bool {
        let Ok(appid) = super::appid(game) else {
            return false;
        };
        let from = self.hidden_steam().cloud_log_from.get(game).copied();
        let logged = from.zip(root()).is_some_and(|(from, root)| {
            exit_sync_finished(&read_from(&root.join(CLOUD_LOG), from), appid)
        });
        logged || self.cloud_change_settled(game, appid)
    }

    /// Notes `game`'s change number in Steam Cloud as it starts, in the
    /// background: the start doesn't wait on Steam for it.
    fn note_cloud_change_number(&self, game: &GameId) {
        let Ok(appid) = super::appid(game) else {
            return;
        };
        let (service, game) = (self.this(), game.clone());
        let _ = std::thread::Builder::new()
            .name("steam-cloud-change".into())
            .spawn(move || {
                let Some(service) = service.upgrade() else {
                    return;
                };
                let Ok(Some(session)) = service.steam_session() else {
                    return;
                };
                if let Ok(number) = cubby_steam::cloud::change_number(&session, appid, None) {
                    service
                        .hidden_steam()
                        .cloud_change_from
                        .insert(game, number);
                }
            });
    }

    /// Whether `game`'s change number in Steam Cloud has moved since it
    /// started, and stayed put since Cubby last asked.
    ///
    /// Workaround: the client sends a batch file by file, and the number
    /// moves with each, so it's taken as done once it holds still for
    /// [`CLOUD_ASK_EVERY`]. Can go if Steam tells other sessions when a
    /// batch is complete.
    fn cloud_change_settled(&self, game: &GameId, appid: u32) -> bool {
        let (from, seen) = {
            let state = self.hidden_steam();
            let Some(from) = state.cloud_change_from.get(game).copied() else {
                return false;
            };
            (from, state.cloud_change_seen.get(game).copied())
        };
        if seen.is_some_and(|(_, at)| at.elapsed() < CLOUD_ASK_EVERY) {
            return false;
        }
        let Ok(Some(session)) = self.steam_session() else {
            return false;
        };
        let Ok(now) = cubby_steam::cloud::change_number(&session, appid, Some(from)) else {
            return false;
        };
        self.hidden_steam()
            .cloud_change_seen
            .insert(game.clone(), (now, Instant::now()));
        now != from && seen.is_some_and(|(before, _)| before == now)
    }

    /// Refuses to start a game beside a client signed in to another
    /// account than Cubby's: the game would run as that account, its saves
    /// and achievements going there.
    fn check_hidden_steam_account(&self) -> Result<(), Error> {
        match self.hidden_steam_account(self.steam_account().as_ref()) {
            Some(ClientAccount::Other(name)) => Err(Error::new(
                ErrorKind::WrongState,
                format!(
                    "Steam’s client is signed in as {name}, not your account in Cubby: \
                     switch it in Accounts, then play"
                ),
            )),
            _ => Ok(()),
        }
    }

    /// Where the client's own output goes: `state/logs/steam-client.log`.
    fn steam_client_log(&self) -> Result<PathBuf, Error> {
        self.state()
            .map(|state| state.join("logs").join("steam-client.log"))
            .ok_or_else(|| Error::new(ErrorKind::Internal, "this service has no state folder"))
    }

    /// Waits while the client is being told to quit (`hidden_steam_game_exited`).
    fn wait_shut_down(&self) {
        let began = Instant::now();
        while self.hidden_steam().shutting_down && began.elapsed() < SHUTDOWN_WITHIN {
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Whether `game` starts beside the hidden client: any Steam game
    /// installed, by Cubby or the user's own client, in Cubby's Flatpak.
    pub(crate) fn runs_beside_hidden_steam(&self, game: &GameId) -> bool {
        available()
            && self
                .library()
                .get(game)
                .is_some_and(|entry| entry.game.install.installation().is_some())
    }

    /// `game` exited (or didn't start): after the last one, the client
    /// quits a while later, if no game started meanwhile.
    pub(crate) fn hidden_steam_game_exited(&self, game: &GameId) {
        let quitting = {
            let mut state = self.hidden_steam();
            if !state.games.remove(game) || !state.games.is_empty() {
                return;
            }
            state.quitting += 1;
            state.quitting
        };
        let service = self.this();
        let _ = std::thread::Builder::new()
            .name("steam-linger".into())
            .spawn(move || {
                std::thread::sleep(LINGER);
                if let Some(service) = service.upgrade() {
                    service.shut_down_hidden_steam(Some(quitting));
                }
            });
    }

    /// Quits the client if no game runs beside it, and (with `planned`)
    /// no game started since that quit was planned; waits until it has.
    /// The daemon calls it as it stops, so the client doesn't outlive it.
    pub(crate) fn shut_down_hidden_steam(&self, planned: Option<u64>) {
        {
            let mut state = self.hidden_steam();
            let replanned = planned.is_some_and(|planned| planned != state.quitting);
            if replanned || !state.games.is_empty() || !available() || !running() {
                return;
            }
            state.shutting_down = true;
        }
        quit();
        self.hidden_steam().shutting_down = false;
    }
}

impl Service {
    /// Who the client is signed in as, beside Cubby's `account`; `None`
    /// where there's no hidden client, or Cubby isn't signed in to Steam.
    pub(crate) fn hidden_steam_account(&self, account: Option<&Account>) -> Option<ClientAccount> {
        let account = account.filter(|_| available())?;
        if let Some(stage) = self.hidden_steam().signing_in.clone() {
            return Some(stage);
        }
        let root = root()?;
        let remembered = remembered(&root);
        // Running, its registry says who it's signed in as now, else its
        // connection log; it notes the account to remember only a few
        // seconds after.
        let now = running()
            .then(|| {
                let log = read_from(&root.join("logs/connection_log.txt"), 0);
                if replaced(&log) {
                    return None;
                }
                active_user().or_else(|| logged_on_as(&log))
            })
            .flatten();
        let name_of = |steamid: u64| {
            remembered
                .as_ref()
                .filter(|(remembered, _)| *remembered == steamid)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| "another account".to_owned())
        };
        Some(
            match now.or(remembered.as_ref().map(|(steamid, _)| *steamid)) {
                None => ClientAccount::NotSignedIn,
                Some(steamid) if steamid.to_string() == account.id => ClientAccount::Same,
                Some(steamid) => ClientAccount::Other(name_of(steamid)),
            },
        )
    }

    /// Shows the client to be signed in to (`Request::SignInClient`): to
    /// another account than the one it remembers if it's signed in to one
    /// that isn't Cubby's. Answers at once; the account changes once it's
    /// signed in, and it quits a while later if no game runs.
    pub(crate) fn sign_in_hidden_steam(&self) -> Result<Response, Error> {
        let root = root().filter(|_| available()).ok_or_else(|| {
            Error::new(
                ErrorKind::Unsupported,
                "Steam’s client runs only in Cubby’s Flatpak",
            )
        })?;
        let switching = matches!(
            self.hidden_steam_account(self.steam_account().as_ref()),
            Some(ClientAccount::Other(_))
        );
        {
            let mut state = self.hidden_steam();
            if state.signing_in.is_some() {
                return Ok(Response::Done);
            }
            if switching && !state.games.is_empty() {
                return Err(Error::new(
                    ErrorKind::WrongState,
                    "Quit your Steam games first: they run with Steam’s client",
                ));
            }
            state.signing_in = Some(ClientAccount::Starting);
        }
        self.account_changed(Source::Steam);
        let service = self.this();
        let _ = std::thread::Builder::new()
            .name("steam-sign-in".into())
            .spawn(move || {
                let Some(service) = service.upgrade() else {
                    return;
                };
                let log = root.join("logs/connection_log.txt");
                let started = (|| {
                    if switching {
                        service.forget_hidden_steam_sign_in(&root)?;
                    }
                    let from = log_length(&log);
                    if !running() {
                        start(&service.steam_client_log()?)?;
                    }
                    // Up once it talks to Steam's servers: its window shows.
                    let mut up = || {
                        service.hidden_steam().signing_in = Some(ClientAccount::SigningIn);
                        service.account_changed(Source::Steam);
                    };
                    wait_signed_in(&log, from, &mut |_| {}, &mut up, &|| false)
                })();
                if let Err(err) = started {
                    eprintln!("cubbyd: Steam’s client wasn’t signed in to: {err}");
                }
                service.hidden_steam().signing_in = None;
                service.account_changed(Source::Steam);
                // Not needed for a game: it quits as after the last one.
                let quitting = {
                    let mut state = service.hidden_steam();
                    state.quitting += 1;
                    state.quitting
                };
                std::thread::sleep(LINGER);
                service.shut_down_hidden_steam(Some(quitting));
            });
        Ok(Response::Done)
    }

    /// Signs the client out, as Cubby signs out of Steam: it quits and
    /// forgets the account it remembers. Refused while a game runs beside
    /// it. Nothing to do where there's no hidden client.
    pub(crate) fn sign_out_hidden_steam(&self) -> Result<(), Error> {
        let Some(root) = root().filter(|_| available()) else {
            return Ok(());
        };
        if !self.hidden_steam().games.is_empty() {
            return Err(Error::new(
                ErrorKind::WrongState,
                "Quit your Steam games first: they run with Steam’s client",
            ));
        }
        self.forget_hidden_steam_sign_in(&root)
    }

    /// Quits the client and makes it forget its sign-in.
    ///
    /// Workaround: Steam has no command to sign out, so its files are
    /// edited once it has quit, as signing out in its own window leaves
    /// them: the remembered token (`local.vdf`'s `ConnectCache`) gone, no
    /// account remembered (`config/loginusers.vdf`), none signed in to at
    /// start (`AutoLoginUser` in `~/.steam/registry.vdf`). Can go if Steam
    /// takes a sign-out command.
    fn forget_hidden_steam_sign_in(&self, root: &Path) -> Result<(), Error> {
        let io = |err: std::io::Error| {
            Error::new(
                ErrorKind::Io,
                format!("couldn’t sign Steam’s client out: {err}"),
            )
        };
        self.hidden_steam().quitting += 1;
        quit();
        if running() {
            return Err(Error::new(
                ErrorKind::Store,
                "Steam’s client didn’t quit, so it couldn’t be signed out",
            ));
        }
        match std::fs::remove_file(root.join("local.vdf")) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(io(err)),
            _ => {}
        }
        let users = root.join("config/loginusers.vdf");
        if users.exists() {
            std::fs::write(&users, "\"users\"\n{\n}\n").map_err(io)?;
        }
        if let Some(home) = std::env::var_os("HOME") {
            let registry = Path::new(&home).join(".steam/registry.vdf");
            if let Ok(text) = std::fs::read_to_string(&registry) {
                std::fs::write(&registry, without_auto_login(&text)).map_err(io)?;
            }
        }
        Ok(())
    }
}

/// Links a game's folder (`install`) from where the client looks for it,
/// `steamapps/common/NAME`, for the save rules that are inside it.
///
/// Without it the client finds none of those saves there: it sends none up,
/// and takes the ones in the cloud for deleted and removes them (Portal 2,
/// 2026-12-22, stopped only by a conflict).
pub(super) fn link_install(root: &Path, name: &str, install: &Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let mut parts = Path::new(name).components();
    if !matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(_)), None)
    ) {
        return Err(Error::new(ErrorKind::InvalidInput, "not a folder’s name"));
    }
    let common = root.join("steamapps/common");
    let link = common.join(name);
    if install == link {
        return Ok(());
    }
    match std::fs::symlink_metadata(&link) {
        Ok(found) if found.is_symlink() => {
            if std::fs::read_link(&link)? == install {
                return Ok(());
            }
            std::fs::remove_file(&link)?;
        }
        // One the client made, with nothing in it but its own marker.
        Ok(_) if only_markers(&link)? => std::fs::remove_dir_all(&link)?,
        Ok(_) => return Err(Error::new(ErrorKind::AlreadyExists, "files are there")),
        Err(err) if err.kind() == ErrorKind::NotFound => std::fs::create_dir_all(&common)?,
        Err(err) => return Err(err),
    }
    std::os::unix::fs::symlink(install, &link)
}

/// Whether `folder` holds no files but the client's `steam_autocloud.vdf`.
fn only_markers(folder: &Path) -> std::io::Result<bool> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let fine = if entry.file_type()?.is_dir() {
            only_markers(&entry.path())?
        } else {
            entry.file_name() == "steam_autocloud.vdf"
        };
        if !fine {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Has the running client bring `appid`'s cloud saves down itself, and waits
/// until its cloud log says how that went, or [`SYNC_DOWN_WITHIN`].
///
/// It must know the files a game keeps through Steam's API before the game
/// writes to them: one it has no record of, changed in play, it takes for a
/// conflict with the cloud's as the game exits, and sends nothing up
/// (seen with Portal 2's `cfg/config.cfg`, 2026-12-22).
pub(super) fn sync_down(root: &Path, appid: u32) -> bool {
    let log = root.join(CLOUD_LOG);
    let from = log_length(&log);
    let asked = launcher::command(root)
        // With an address that does nothing, or it opens its main window.
        .args(["steam://nop", "+cloud_sync_down", &appid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if asked.is_err() {
        return false;
    }
    let began = Instant::now();
    while began.elapsed() < SYNC_DOWN_WITHIN {
        if let Some(done) = down_sync_finished(&read_from(&log, from), appid) {
            return done;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Tells the client to quit, and waits until it has.
fn quit() {
    let Some(root) = root() else {
        return;
    };
    let _ = launcher::command(&root)
        .arg("-shutdown")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let began = Instant::now();
    while running() && began.elapsed() < SHUTDOWN_WITHIN {
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The account the client in `root` remembers and signs in to at start, if
/// any: its SteamID and name, from `config/loginusers.vdf`.
fn remembered(root: &Path) -> Option<(u64, String)> {
    let text = std::fs::read_to_string(root.join("config/loginusers.vdf")).ok()?;
    remembered_in(&text)
}

/// [`remembered`], from the file's text: the latest of the accounts it
/// signs in to by itself.
fn remembered_in(text: &str) -> Option<(u64, String)> {
    let file = cubby_steam::kv::parse(text)?;
    let users = file.block("users")?;
    users
        .entries()
        .filter(|(_, user)| {
            user.text("AutoLogin") == Some("1") || user.text("RememberPassword") == Some("1")
        })
        .filter_map(|(steamid, user)| {
            let steamid = steamid.parse::<u64>().ok()?;
            let name = user
                .text("PersonaName")
                .or_else(|| user.text("AccountName"))
                .unwrap_or_default()
                .to_owned();
            let at = user
                .text("timestamp")
                .and_then(|at| at.parse::<u64>().ok())
                .unwrap_or(0);
            Some((at, steamid, name))
        })
        .max_by_key(|(at, _, _)| *at)
        .map(|(_, steamid, name)| (steamid, name))
}

/// `registry.vdf`'s text with no account signed in to at start.
fn without_auto_login(text: &str) -> String {
    text.lines()
        .map(|line| match line.find("\"AutoLoginUser\"") {
            Some(at) => format!("{}\"AutoLoginUser\"\t\t\"\"", &line[..at]),
            None => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + if text.ends_with('\n') { "\n" } else { "" }
}

/// Whether the client runs and is signed in: a game can attach at once.
pub(crate) fn ready() -> bool {
    running()
        && root().is_some_and(|root| {
            client_signed_in(&read_from(&root.join("logs/connection_log.txt"), 0))
        })
}

/// Whether the running client is signed in: its registry says so, else
/// its connection log (`log`, read whole). Not once another client took
/// the account's session, whatever the registry still says.
fn client_signed_in(log: &str) -> bool {
    !replaced(log) && (active_user().is_some() || signed_in(log))
}

/// Whether the client runs: the process `~/.steam/steam.pid` names is Steam.
pub(crate) fn running() -> bool {
    steam_pid().is_some()
}

/// The running client's process, as `~/.steam/steam.pid` names it.
fn steam_pid() -> Option<u32> {
    let home = std::env::var_os("HOME")?;
    let pid = std::fs::read_to_string(Path::new(&home).join(".steam/steam.pid"))
        .ok()
        .and_then(|pid| pid.trim().parse::<u32>().ok())?;
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .is_ok_and(|name| name.trim() == "steam")
        .then_some(pid)
}

/// The account the running client is signed in as, from its registry
/// (`~/.steam/registry.vdf`, in Cubby's sandbox home): `None` if it isn't
/// signed in, or its registry doesn't say.
fn active_user() -> Option<u64> {
    let pid = steam_pid()?;
    let home = std::env::var_os("HOME")?;
    let text = std::fs::read_to_string(Path::new(&home).join(".steam/registry.vdf")).ok()?;
    active_user_in(&text, pid)
}

/// [`active_user`], from the registry's text and the client's process:
/// `ActiveProcess/ActiveUser` under `HKCU/Software/Valve/Steam`, an
/// account ID, non-zero while signed in. A registry naming another
/// process (`ActiveProcess/pid`) is an earlier run's, and says nothing.
fn active_user_in(text: &str, pid: u32) -> Option<u64> {
    let file = cubby_steam::kv::parse(text)?;
    let process = file
        .block("Registry")?
        .block("HKCU")?
        .block("Software")?
        .block("Valve")?
        .block("Steam")?
        .block("ActiveProcess")?;
    if let Some(theirs) = process
        .text("pid")
        .and_then(|pid| pid.trim().parse::<u32>().ok())
        && theirs != pid
    {
        return None;
    }
    let id = process
        .text("ActiveUser")?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)?;
    // An account ID, or (in case) a whole SteamID.
    Some(if id >= INDIVIDUAL {
        id
    } else {
        INDIVIDUAL + id
    })
}

/// Starts the client, hidden, in a process group of its own; its output
/// goes to Cubby's log of it, `log`. Downloads it first if it must be.
fn start(log: &Path) -> Result<(), Error> {
    let io =
        |err: std::io::Error| Error::new(ErrorKind::Io, format!("couldn’t start Steam: {err}"));
    if let Some(folder) = log.parent() {
        std::fs::create_dir_all(folder).map_err(io)?;
    }
    let log = std::fs::File::create(log).map_err(io)?;
    let root = root().ok_or_else(|| Error::new(ErrorKind::Internal, "XDG_DATA_HOME isn’t set"))?;
    launcher::ready(&root)?;
    let mut command = launcher::command(&root);
    command
        .args(HIDDEN)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(io)?)
        .stderr(log);
    // Workaround, as com.valvesoftware.Steam's: the Flatpak unsets TZ (Wine
    // reads the zone itself), and Steam then shows times in UTC.
    if std::env::var_os("TZ").is_none()
        && let Ok(zone) = std::fs::read_to_string("/etc/timezone")
        && Path::new("/usr/share/zoneinfo").join(zone.trim()).is_file()
    {
        command.env("TZ", zone.trim());
    }
    use std::os::unix::process::CommandExt;
    let mut child = command.process_group(0).spawn().map_err(io)?;
    // Collected when it exits, so it doesn't linger as a zombie.
    let _ = std::thread::Builder::new()
        .name("steam-client".into())
        .spawn(move || {
            while let Ok(status) = child.wait()
                && launcher::start_again(status.code())
            {
                match command.spawn() {
                    Ok(again) => child = again,
                    Err(err) => {
                        eprintln!("cubbyd: Steam’s client didn’t start again: {err}");
                        return;
                    }
                }
            }
        });
    Ok(())
}

/// The length of the client's log now, to read what it says from here.
fn log_length(log: &Path) -> u64 {
    std::fs::metadata(log).map_or(0, |meta| meta.len())
}

/// Waits until the client says it's signed in, in its registry or its
/// connection log (`log`, from byte `from` on). It asks the user to sign in, in its own
/// window, when it has no saved sign-in: the start card says so (`report`)
/// after a while. `up` is told once it talks to Steam's servers, started.
fn wait_signed_in(
    log: &Path,
    from: u64,
    report: &mut dyn FnMut(StartStep),
    up: &mut dyn FnMut(),
    stopped: &dyn Fn() -> bool,
) -> Result<(), Error> {
    let began = Instant::now();
    let (mut asked, mut talked) = (false, false);
    while began.elapsed() < SIGN_IN_WITHIN {
        std::thread::sleep(Duration::from_millis(500));
        if stopped() {
            return Err(Error::new(
                ErrorKind::Cancelled,
                "stopped before it started",
            ));
        }
        let text = read_from(log, from);
        if replaced(&text) {
            return Err(other_client());
        }
        if client_signed_in(&text) {
            return Ok(());
        }
        if !talked && latest_state(&text).is_some() {
            up();
            talked = true;
        }
        if !asked && began.elapsed() > ASKING_AFTER {
            report(StartStep::SteamAsking);
            asked = true;
        }
    }
    Err(Error::new(
        ErrorKind::Store,
        "Steam didn’t sign in: sign in to Steam in its window, then play again",
    ))
}

/// Whether, in a stretch of the client's cloud log, it finished the sync it
/// runs as `appid` exits: `Starting sync (up,AC Exit,)`, then both `Upload
/// complete in build list` and the change it's at (`Successfully synced`
/// after sending saves up, `Currently already synced` with none to send). A
/// conflict finishes it too: it sends nothing until the user has chosen.
///
/// Workaround: the client says nothing when it's done but this log. Steam
/// Cloud's change number says it on Cubby's own connection, except when
/// nothing new was sent; then this alone does, and a reworded log means a
/// minute's wait. Can go if the client announces its sync.
fn exit_sync_finished(log: &str, appid: u32) -> bool {
    let tag = format!("[AppID {appid}]");
    let (mut exiting, mut uploaded, mut synced) = (false, false, false);
    for line in log.lines().filter(|line| line.contains(&tag)) {
        if line.contains("Starting sync (up,AC Exit") {
            (exiting, uploaded, synced) = (true, false, false);
        } else if exiting {
            uploaded |= line.contains("Upload complete in build list");
            synced |= says_synced(line);
            if (uploaded && synced) || line.contains("Upload failed due to conflicts") {
                return true;
            }
        }
    }
    false
}

/// Whether, in a stretch of the client's cloud log, it brought `appid`'s
/// saves down (`Starting sync (AC Launch,down,)`), or couldn't; `None`
/// until it says.
fn down_sync_finished(log: &str, appid: u32) -> Option<bool> {
    let tag = format!("[AppID {appid}]");
    log.lines()
        .filter(|line| line.contains(&tag))
        .skip_while(|line| !(line.contains("Starting sync (") && line.contains("down,")))
        .find_map(|line| {
            if says_synced(line) {
                return Some(true);
            }
            let line = line.to_lowercase();
            (line.contains("conflict") || line.contains("failed")).then_some(false)
        })
}

/// Whether a line of the client's cloud log says it has the cloud's change.
fn says_synced(line: &str) -> bool {
    line.contains("Successfully synced") || line.contains("already synced")
}

/// The text of `log` from byte `from` on; a log Steam started afresh (now
/// shorter) is read from its start.
fn read_from(log: &Path, from: u64) -> String {
    use std::io::Seek;
    let Ok(mut file) = std::fs::File::open(log) else {
        return String::new();
    };
    let length = file.metadata().map_or(0, |meta| meta.len());
    let from = if length < from { 0 } else { from };
    let mut text = String::new();
    if file.seek(std::io::SeekFrom::Start(from)).is_ok() {
        let _ = file.read_to_string(&mut text);
    }
    text
}

/// The latest state line in a stretch of the client's connection log,
/// from its state on: its lines read `[date] [Logged On, …] [U:1:ID] …`,
/// `[Logged Off, …]`, `[Connecting, …]`. The registry has no such state:
/// this alone says the client has reached Steam's servers, while it's
/// signed in to.
fn latest_state(log: &str) -> Option<&str> {
    log.lines()
        .filter_map(|line| line.split_once("] [").map(|(_, state)| state))
        .rfind(|state| state.starts_with("Logged") || state.starts_with("Connect"))
}

/// The port a running Steam client holds (Remote Play's): taken, and not by
/// Cubby's client, another Steam is open.
const STEAM_PORT: u16 = 27036;

/// Whether another Steam client is open (Flathub's, say): one Steam per
/// user on a machine. Its games talk to their client over local ports,
/// which every app shares, so Cubby's games reach the wrong one and fail.
fn another_steam(root: &Path) -> bool {
    if std::net::TcpListener::bind(("0.0.0.0", STEAM_PORT)).is_ok() {
        return false;
    }
    // Taken: by Cubby's client, unless it found it taken as it started.
    !running() || !kept_port(&read_from(&root.join("logs/console_log.txt"), 0))
}

/// Whether the client's latest run, in its console log, got
/// [`STEAM_PORT`]: it says when it couldn't.
fn kept_port(log: &str) -> bool {
    let run = log.rfind("Client version:").map_or(log, |at| &log[at..]);
    !run.contains(&format!("Could not bind socket to 0.0.0.0:{STEAM_PORT}"))
}

fn other_client() -> Error {
    Error::new(
        ErrorKind::WrongState,
        "Steam reported a sign-in elsewhere. Close the other Steam app and try again.",
    )
}

/// Whether the latest the client's connection log says is that another
/// client took the account's session: it won't sign in again by itself.
///
/// Workaround: only its log says so; its registry may still name the
/// account. Can go if Steam's registry or another file says it.
fn replaced(log: &str) -> bool {
    let last = |what: &str| log.rfind(what);
    last("Session Replaced").is_some_and(|at| last("Logged On").is_none_or(|on| at > on))
}

/// Whether the latest state in a stretch of the client's log is signed in.
///
/// Workaround: a fallback for when the client's registry doesn't say
/// ([`active_user`]); it breaks if Valve rewords the log. Can go once the
/// registry is seen to say it on every client.
fn signed_in(log: &str) -> bool {
    latest_state(log).is_some_and(|state| state.starts_with("Logged On"))
}

/// The SteamID the client is signed in as, if the latest state in a
/// stretch of its log is signed in: its account ID (`[U:1:ID]`) on top of
/// an individual account's base.
fn logged_on_as(log: &str) -> Option<u64> {
    let state = latest_state(log).filter(|state| state.starts_with("Logged On"))?;
    let (_, rest) = state.split_once("[U:1:")?;
    let (id, _) = rest.split_once(']')?;
    Some(INDIVIDUAL + id.parse::<u64>().ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_is_shown_a_games_own_folder_and_no_files_are_lost() {
        let home = tempfile::tempdir().unwrap();
        let (root, game) = (
            home.path().join("Steam"),
            home.path().join("games/Portal 2"),
        );
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("a.sav"), b"save").unwrap();
        let there = root.join("steamapps/common/Portal 2");
        // What the client left there before gives way.
        std::fs::create_dir_all(there.join("portal2/SAVE")).unwrap();
        std::fs::write(there.join("portal2/SAVE/steam_autocloud.vdf"), b"").unwrap();
        for _ in 0..2 {
            link_install(&root, "Portal 2", &game).unwrap();
            assert_eq!(std::fs::read(there.join("a.sav")).unwrap(), b"save");
        }
        // Moved: the link follows, and the old folder keeps its files.
        let moved = home.path().join("elsewhere");
        std::fs::create_dir_all(&moved).unwrap();
        link_install(&root, "Portal 2", &moved).unwrap();
        assert_eq!(std::fs::read_link(&there).unwrap(), moved);
        assert!(game.join("a.sav").is_file());
        // Real files there stay.
        let other = root.join("steamapps/common/Other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("b.sav"), b"save").unwrap();
        assert!(link_install(&root, "Other", &game).is_err());
        assert!(other.join("b.sav").is_file());
        for name in ["", "..", "../x", "a/b", "/"] {
            assert!(link_install(&root, name, &game).is_err(), "{name}");
        }
    }

    #[test]
    fn a_sync_down_is_finished_once_the_client_says_how_it_went() {
        let line = |text: &str| format!("[2026-12-22 00:32:12] [AppID 620] {text}\n");
        let start = line("Starting sync (init,)") + &line("Starting sync (AC Launch,down,)");
        assert_eq!(down_sync_finished(&start, 620), None);
        let going = start.clone()
            + &line("Attempting to sync from local change number '0' to global change number '5'")
            + &line("Need to download file cfg/config.cfg");
        assert_eq!(down_sync_finished(&going, 620), None);
        let done = going.clone() + &line("Successfully synced to ChangeNumber 5");
        assert_eq!(down_sync_finished(&done, 620), Some(true));
        assert_eq!(down_sync_finished(&done, 1030300), None);
        let had = start + &line("Currently already synced to global change number '5'");
        assert_eq!(down_sync_finished(&had, 620), Some(true));
        let conflict = going + &line("Sync conflict for file cfg/config.cfg");
        assert_eq!(down_sync_finished(&conflict, 620), Some(false));
        // Another sync's word before it doesn't count.
        let before = line("Successfully synced to ChangeNumber 4") + &line("Starting sync (down,)");
        assert_eq!(down_sync_finished(&before, 620), None);
    }

    #[test]
    fn the_exit_sync_is_finished_once_the_client_says_where_it_is() {
        let start = "[2026-12-01 09:31:28] [AppID 367520] Starting sync (up,AC Exit,)\n\
                     [2026-12-01 09:31:28] [AppID 367520] AutoCloud complete\n";
        assert!(!exit_sync_finished(start, 367520));
        let nothing_new = format!(
            "{start}[2026-12-01 09:31:28] [AppID 367520] Currently already synced to global \
             change number '39', should be nothing to download\n\
             [2026-12-01 09:31:28] [AppID 367520] Upload complete in build list\n"
        );
        assert!(exit_sync_finished(&nothing_new, 367520));
        assert!(!exit_sync_finished(&nothing_new, 620));
        let uploading =
            format!("{start}[2026-12-01 09:30:40] [AppID 367520] Upload complete in build list\n");
        assert!(!exit_sync_finished(&uploading, 367520));
        let sent = format!(
            "{uploading}[2026-12-01 09:30:40] [AppID 367520] Successfully synced to ChangeNumber 39\n"
        );
        assert!(exit_sync_finished(&sent, 367520));
        // Portal 2's, 2026-12-22: it waits for the user, not for Cubby.
        let conflict = format!(
            "{start}[2026-12-01 09:31:28] [AppID 367520] Sync conflict for file cfg/config.cfg\n\
             [2026-12-01 09:31:28] [AppID 367520] Upload failed due to conflicts in build list\n"
        );
        assert!(exit_sync_finished(&conflict, 367520));
        // A sync from before the game's exit doesn't count.
        assert!(!exit_sync_finished(
            "[2026-12-01 09:00:00] [AppID 367520] Starting sync (down,)\n\
             [2026-12-01 09:00:00] [AppID 367520] Successfully synced to ChangeNumber 38\n\
             [2026-12-01 09:00:00] [AppID 367520] Upload complete in build list\n",
            367520
        ));
    }

    #[test]
    fn the_port_is_kept_unless_the_latest_run_found_it_taken() {
        let earlier = "[2026-12-01 16:46:40] Client version: 1\n\
                       [2026-12-01 16:46:50] Could not bind socket to 0.0.0.0:27036: 98\n";
        assert!(!kept_port(earlier));
        let later = format!("{earlier}[2026-12-01 17:30:00] Client version: 1\n");
        assert!(kept_port(&later));
        assert!(kept_port(""));
    }

    #[test]
    fn another_clients_sign_in_is_seen_until_this_one_is_on_again() {
        let on = "[2026-12-01 16:46:50] [Logged On, 4, 7] [U:1:1] RecvMsgClientLogOnResponse() : processing complete\n";
        let off = format!(
            "{on}[2026-12-01 16:48:32] [Logged On, 4, 7] [U:1:1] RecvMsgClientLoggedOff('Session Replaced')\n\
             [2026-12-01 16:48:32] [Logged Off, 4, 0] [U:1:1] ConnectionDisconnected() not auto reconnecting due to Session Replaced\n"
        );
        assert!(!replaced(on));
        assert!(replaced(&off));
        assert!(!client_signed_in(&off));
        assert!(!signed_in(&off));
        let back = format!(
            "{off}[2026-12-01 16:50:00] [Logged On, 4, 7] [U:1:1] RecvMsgClientLogOnResponse() : 'OK'\n"
        );
        assert!(!replaced(&back));
    }

    #[test]
    fn signed_in_is_the_latest_state_the_log_gives() {
        let log = "[2026-12-01 05:16:36] [Logged Off, 0, 0] [U:1:0] StartAutoReconnect()\n\
                   [2026-12-01 05:17:02] [Logged On, 4, 11] [U:1:1] RecvMsgClientLogOnResponse()\n";
        assert!(signed_in(log));
        let later =
            format!("{log}[2026-12-01 06:00:00] [Logged Off, 0, 0] [U:1:1] Log session ended\n");
        assert!(!signed_in(&later));
        assert!(!signed_in(""));
        assert!(!signed_in(
            "[2026-12-01 05:16:36] IPv6 HTTP connectivity test\n"
        ));
    }

    #[test]
    fn the_account_remembered_is_the_latest_signed_in_to_by_itself() {
        let users = r#""users"
{
    "76561190000000001"
    {
        "AccountName"   "old"
        "PersonaName"   "Old"
        "RememberPassword"  "1"
        "AutoLogin"     "1"
        "timestamp"     "100"
    }
    "76561190000000002"
    {
        "AccountName"   "new"
        "PersonaName"   "New"
        "RememberPassword"  "1"
        "AutoLogin"     "1"
        "timestamp"     "200"
    }
    "76561190000000003"
    {
        "AccountName"   "forgotten"
        "RememberPassword"  "0"
        "AutoLogin"     "0"
        "timestamp"     "300"
    }
}
"#;
        assert_eq!(
            remembered_in(users),
            Some((76561190000000002, "New".into()))
        );
        assert_eq!(remembered_in("\"users\"\n{\n}\n"), None);
    }

    #[test]
    fn signing_out_leaves_no_account_signed_in_to_at_start() {
        let registry =
            "\t\t\t\t\t\"AutoLoginUser\"\t\t\"someone\"\n\t\t\t\t\t\"Language\"\t\t\"english\"\n";
        assert_eq!(
            without_auto_login(registry),
            "\t\t\t\t\t\"AutoLoginUser\"\t\t\"\"\n\t\t\t\t\t\"Language\"\t\t\"english\"\n"
        );
    }

    #[test]
    fn the_account_signed_in_now_is_read_from_the_log() {
        let log = "[2026-12-01 08:14:07] [Logging On, 4, 7] [U:1:1025624710] Logging on\n\
                   [2026-12-01 08:14:08] [Logged On, 4, 7] [U:1:1025624710] RecvMsgClientLogOnResponse()\n\
                   [2026-12-01 08:14:08] CClientJobGetClientUpdateHosts: received update\n";
        assert_eq!(logged_on_as(log), Some(76_561_198_985_890_438));
        assert_eq!(
            logged_on_as("[2026-12-01 08:14:07] [Connecting, 0, 0] [U:1:0] Connect()\n"),
            None
        );
        assert!(latest_state("[2026-12-01 08:14:07] IPv6 test\n").is_none());
    }

    #[test]
    fn the_registry_says_who_the_running_client_is_signed_in_as() {
        let registry = |process: &str| {
            format!(
                "\"Registry\"\n{{\n\t\"HKLM\"\n\t{{\n\t\t\"Software\" {{ \"Valve\" {{ \"Steam\" {{ \
                 \"SteamPID\" \"0\" }} }} }}\n\t}}\n\t\"HKCU\"\n\t{{\n\t\t\"Software\"\n\t\t{{\n\t\t\t\
                 \"Valve\"\n\t\t\t{{\n\t\t\t\t\"Steam\"\n\t\t\t\t{{\n\t\t\t\t\t\"language\"\t\t\"english\"\n\
                 \t\t\t\t\t\"AutoLoginUser\"\t\t\"someone\"\n{process}\t\t\t\t}}\n\t\t\t}}\n\t\t}}\n\t}}\n}}\n"
            )
        };
        let signed_in = registry(
            "\t\t\t\t\t\"ActiveProcess\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"pid\"\t\t\"4242\"\n\
             \t\t\t\t\t\t\"SteamClientDll\"\t\t\"/x/steamclient.so\"\n\
             \t\t\t\t\t\t\"ActiveUser\"\t\t\"1025624710\"\n\t\t\t\t\t}\n",
        );
        assert_eq!(
            active_user_in(&signed_in, 4242),
            Some(76_561_198_985_890_438)
        );
        // An earlier run's, left behind.
        assert_eq!(active_user_in(&signed_in, 7), None);
        let signed_out = signed_in.replace("1025624710", "0");
        assert_eq!(active_user_in(&signed_out, 4242), None);
        // Quit: no ActiveProcess at all.
        assert_eq!(active_user_in(&registry(""), 4242), None);
        // No pid noted: taken as this run's.
        let no_pid = signed_in.replace("\"pid\"\t\t\"4242\"", "");
        assert_eq!(active_user_in(&no_pid, 4242), Some(76_561_198_985_890_438));
    }

    #[test]
    fn a_log_steam_started_afresh_is_read_from_its_start() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("connection_log.txt");
        std::fs::write(&log, "short\n").unwrap();
        assert_eq!(read_from(&log, 1000), "short\n");
        assert_eq!(read_from(&log, 2), "ort\n");
    }
}
