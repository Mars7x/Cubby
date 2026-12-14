//! A game's anti-cheat (`Request::AntiCheat`): which systems it uses and how
//! they stand on Linux, put together from AreWeAntiCheatYet's community list
//! (a game's Steam app id or Epic namespace, else its name), Steam's own word
//! for its games (Valve's Steam Deck testing, and the store page's kernel
//! anti-cheat notice), and the installed game's own files. Everything is
//! kept on disk, so a game's page has it at once; it's all looked at again in
//! the background after starting.

use crate::Service;
use serde::{Deserialize, Serialize};
use skiff_core::{GameId, Source};
use skiff_proto::{AntiCheat, AntiCheatLinux, BanRisk, Error, Response};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// AreWeAntiCheatYet's list of games with anti-cheat.
const LIST_URL: &str =
    "https://raw.githubusercontent.com/AreWeAntiCheatYet/AreWeAntiCheatYet/HEAD/games.json";
/// How long the list is used before it's asked for again.
const LIST_REFRESH: Duration = Duration::from_secs(24 * 60 * 60);
/// How long Steam's word for a game is used before it's asked again.
const STEAM_REFRESH: u64 = 7 * 24 * 60 * 60;
/// How long after starting everything is looked at again.
const WARM_AFTER: Duration = Duration::from_secs(30);

/// What the daemon keeps of anti-cheat while it runs.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// The community list, read from disk the first time it's needed.
    list: Mutex<Option<List>>,
    /// Steam's word for each game, by app id, read from disk the first time.
    steam: Mutex<Option<HashMap<u32, SteamWord>>>,
}

/// One game on the community list.
#[derive(Debug, Clone, Deserialize)]
struct Listed {
    name: String,
    status: String,
    #[serde(default)]
    anticheats: Vec<String>,
    #[serde(default, rename = "storeIds")]
    store_ids: StoreIds,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct StoreIds {
    #[serde(default)]
    steam: Option<String>,
    #[serde(default)]
    epic: Option<EpicIds>,
}

#[derive(Debug, Clone, Deserialize)]
struct EpicIds {
    namespace: String,
}

/// The community list, looked up by store and name.
#[derive(Debug, Default)]
struct List {
    games: Vec<Listed>,
    by_steam: HashMap<u32, usize>,
    by_epic: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
}

impl List {
    fn new(games: Vec<Listed>) -> List {
        let mut list = List::default();
        for (at, game) in games.iter().enumerate() {
            if let Some(appid) = game.store_ids.steam.as_ref().and_then(|id| id.parse().ok()) {
                list.by_steam.insert(appid, at);
            }
            if let Some(epic) = &game.store_ids.epic {
                list.by_epic.insert(epic.namespace.clone(), at);
            }
            list.by_name.insert(plain(&game.name), at);
        }
        list.games = games;
        list
    }

    /// The game: by its store's id where the list has one, else by name.
    fn find(&self, appid: Option<u32>, namespace: Option<&str>, title: &str) -> Option<&Listed> {
        appid
            .and_then(|appid| self.by_steam.get(&appid))
            .or_else(|| namespace.and_then(|namespace| self.by_epic.get(namespace)))
            .or_else(|| self.by_name.get(&plain(title)))
            .map(|at| &self.games[*at])
    }
}

/// A title for matching: letters and digits, lower case ("Rocket League®"
/// is "rocketleague").
fn plain(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// What Steam says of a game's anti-cheat, and when it was asked.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SteamWord {
    /// Valve's Steam Deck testing found its anti-cheat keeps it off Linux
    /// (`None`: not tested).
    deck_blocked: Option<bool>,
    /// The anti-cheat its store page names.
    named: Vec<String>,
    /// The store page says one runs in the kernel.
    kernel: bool,
    /// When this was asked, in Unix seconds.
    asked: u64,
}

/// What an installed game's own files show.
#[derive(Debug, Default, PartialEq, Eq)]
struct Shipped {
    systems: Vec<String>,
    /// It ships the anti-cheat's Linux library: its developer turned Linux
    /// on.
    linux: bool,
}

/// The anti-cheat an installed game's folder shows, looked for a few
/// folders deep: Easy Anti-Cheat's and BattlEye's folders and libraries.
fn shipped(folder: &Path) -> Shipped {
    let mut found = Shipped::default();
    let add = |system: &str, found: &mut Shipped| {
        if !found.systems.iter().any(|known| known == system) {
            found.systems.push(system.to_owned());
        }
    };
    let mut pending = vec![(folder.to_owned(), 0)];
    let mut looked = 0;
    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            looked += 1;
            if looked > 20_000 {
                return found;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("easyanticheat") {
                add("Easy Anti-Cheat", &mut found);
            }
            if name == "battleye" || name.starts_with("beclient") || name.starts_with("beservice") {
                add("BattlEye", &mut found);
            }
            if name == "easyanticheat_x64.so"
                || name == "easyanticheat.so"
                || name == "beclient_x64.so"
            {
                found.linux = true;
            }
            if depth < 4 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push((entry.path(), depth + 1));
            }
        }
    }
    found
}

/// The same name for one system from every source ("BattleEye" is
/// BattlEye).
fn named(system: &str) -> String {
    let plain = plain(system);
    match plain.as_str() {
        "battleye" | "battleeye" => "BattlEye".to_owned(),
        "easyanticheat" | "eac" => "Easy Anti-Cheat".to_owned(),
        // "VAC (Valve Anti-Cheat)", as Steam's store names it.
        _ if plain == "vac" || plain.starts_with("vacvalve") || plain == "valveanticheat" => {
            "VAC".to_owned()
        }
        _ => system.trim().to_owned(),
    }
}

/// The report from what each source said. `steam`: the game is Steam's, so
/// its ban risk is judged by whether it runs beside Steam's own client
/// (`beside`, decision 0023): beside it, there's none; without it, its
/// anti-cheat (VAC included) may take that amiss. Anything else has no ban
/// risk judged.
fn report(
    listed: Option<&Listed>,
    word: Option<&SteamWord>,
    files: &Shipped,
    steam: bool,
    beside: bool,
) -> Option<AntiCheat> {
    let mut systems: Vec<String> = Vec::new();
    let mut sources = Vec::new();
    let mut take = |names: &[String], source: &str, sources: &mut Vec<String>| {
        if names.is_empty() {
            return;
        }
        for name in names {
            let name = named(name);
            if !systems.contains(&name) {
                systems.push(name);
            }
        }
        if !sources.iter().any(|known: &String| known == source) {
            sources.push(source.to_owned());
        }
    };
    if let Some(listed) = listed {
        take(&listed.anticheats, "AreWeAntiCheatYet", &mut sources);
    }
    if let Some(word) = word {
        take(&word.named, "Steam", &mut sources);
        if word.deck_blocked == Some(true) && !sources.iter().any(|known| known == "Steam") {
            sources.push("Steam".to_owned());
        }
    }
    take(&files.systems, "Game files", &mut sources);
    let linux = match listed.map(|listed| listed.status.as_str()) {
        Some("Supported") => AntiCheatLinux::Supported,
        Some("Running") => AntiCheatLinux::Running,
        Some("Broken") => AntiCheatLinux::Broken,
        Some("Denied") => AntiCheatLinux::Denied,
        _ if word.is_some_and(|word| word.deck_blocked == Some(true)) => AntiCheatLinux::Denied,
        _ if files.linux => AntiCheatLinux::Supported,
        _ => AntiCheatLinux::Unknown,
    };
    if systems.is_empty() && linux == AntiCheatLinux::Unknown {
        return None;
    }
    // VAC too: it acts on VAC-secured servers, and a game that reaches them
    // without Steam's own client may be taken amiss there.
    // Beside Steam's own client, the anti-cheat sees what it would on
    // Steam; only one that keeps Linux out remains a risk.
    let ban_risk = steam.then_some(
        if matches!(linux, AntiCheatLinux::Denied | AntiCheatLinux::Broken) {
            BanRisk::Yes
        } else if beside {
            BanRisk::No
        } else {
            BanRisk::Possible
        },
    );
    Some(AntiCheat {
        systems,
        kernel: word.is_some_and(|word| word.kernel),
        linux,
        ban_risk,
        sources,
    })
}

fn now() -> u64 {
    crate::util::unix(SystemTime::now())
}

impl Service {
    fn anticheat_folder(&self) -> Option<PathBuf> {
        Some(self.cache()?.join("anticheat"))
    }

    /// The community list, read from disk the first time.
    fn anticheat_list(&self) -> std::sync::MutexGuard<'_, Option<List>> {
        let mut list = crate::util::lock(&self.anti_cheat.list);
        if list.is_none() {
            let games = self
                .anticheat_folder()
                .and_then(|folder| std::fs::read(folder.join("games.json")).ok())
                .and_then(|bytes| serde_json::from_slice::<Vec<Listed>>(&bytes).ok())
                .unwrap_or_default();
            *list = Some(List::new(games));
        }
        list
    }

    /// Steam's word for each game, read from disk the first time.
    fn steam_words(&self) -> std::sync::MutexGuard<'_, Option<HashMap<u32, SteamWord>>> {
        let mut words = crate::util::lock(&self.anti_cheat.steam);
        if words.is_none() {
            *words = Some(
                self.anticheat_folder()
                    .and_then(|folder| std::fs::read(folder.join("steam.json")).ok())
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default(),
            );
        }
        words
    }

    fn keep_steam_words(&self) {
        let Some(folder) = self.anticheat_folder() else {
            return;
        };
        let bytes = serde_json::to_vec(self.steam_words().as_ref().unwrap_or(&HashMap::new()))
            .unwrap_or_default();
        let _ = std::fs::create_dir_all(&folder);
        let _ = crate::disk::write_atomically(&folder.join("steam.json"), &bytes);
    }

    /// Asks Steam about `appid`'s anti-cheat, and keeps what it says.
    #[cfg(feature = "steam")]
    fn ask_steam_word(&self, appid: u32) -> Option<SteamWord> {
        let deck = skiff_steam::library::deck_anticheat_blocked(appid).ok()?;
        let page = skiff_steam::library::store_anticheat(appid).ok()?;
        let word = SteamWord {
            deck_blocked: deck,
            named: page.anticheat,
            kernel: page.kernel,
            asked: now(),
        };
        self.steam_words()
            .get_or_insert_with(HashMap::new)
            .insert(appid, word.clone());
        Some(word)
    }

    #[cfg(not(feature = "steam"))]
    fn ask_steam_word(&self, _appid: u32) -> Option<SteamWord> {
        None
    }

    /// `game`'s anti-cheat (`Request::AntiCheat`): from what's kept, asking
    /// Steam about one of its games only if it never has.
    pub(crate) fn anti_cheat(&self, game: &GameId) -> Result<Response, Error> {
        let (title, folder, namespace) = {
            let library = self.library();
            let entry = library
                .get(game)
                .ok_or_else(|| crate::service::unknown(game))?;
            #[cfg(feature = "epic")]
            let namespace = entry
                .services
                .epic
                .as_ref()
                .map(|epic| epic.namespace.clone());
            #[cfg(not(feature = "epic"))]
            let namespace: Option<String> = None;
            (
                entry.game.title.clone(),
                entry.game.install.installation().map(|i| i.path.clone()),
                namespace,
            )
        };
        let steam = game.source() == Source::Steam;
        let appid = steam.then(|| game.key().parse::<u32>().ok()).flatten();
        let word = match appid {
            Some(appid) => {
                let kept = self
                    .steam_words()
                    .as_ref()
                    .and_then(|words| words.get(&appid).cloned());
                match kept {
                    Some(word) => Some(word),
                    None => {
                        let word = self.ask_steam_word(appid);
                        if word.is_some() {
                            self.keep_steam_words();
                        }
                        word
                    }
                }
            }
            None => None,
        };
        let files = folder.as_deref().map(shipped).unwrap_or_default();
        let list = self.anticheat_list();
        let listed = list
            .as_ref()
            .and_then(|list| list.find(appid, namespace.as_deref(), &title));
        #[cfg(feature = "steam")]
        let beside = steam && self.runs_beside_hidden_steam(game);
        #[cfg(not(feature = "steam"))]
        let beside = false;
        Ok(Response::AntiCheat(report(
            listed,
            word.as_ref(),
            &files,
            steam,
            beside,
        )))
    }

    /// Fetches the community list if it's due, and reads it again.
    fn refresh_anticheat_list(&self) -> Result<(), String> {
        let folder = self.anticheat_folder().ok_or("no data folder")?;
        let file = folder.join("games.json");
        let fresh = std::fs::metadata(&file)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age < LIST_REFRESH);
        if fresh {
            return Ok(());
        }
        let body = ureq::get(LIST_URL)
            .call()
            .map_err(|err| format!("couldn't fetch AreWeAntiCheatYet's list: {err}"))?
            .body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_to_vec()
            .map_err(|err| err.to_string())?;
        // Only a list that reads is kept.
        let games: Vec<Listed> = serde_json::from_slice(&body).map_err(|err| err.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
        crate::disk::write_atomically(&file, &body).map_err(|err| err.to_string())?;
        *crate::util::lock(&self.anti_cheat.list) = Some(List::new(games));
        Ok(())
    }

    /// Looks at every game's anti-cheat again, in the background: the
    /// community list if it's due, then Steam's word for each Steam game
    /// not asked about lately, a few at a time.
    fn warm_anti_cheat(&self) {
        if let Err(err) = self.refresh_anticheat_list() {
            eprintln!("skiffd: {err}");
        }
        let due: Vec<u32> = {
            let words = self.steam_words();
            let words = words.as_ref();
            self.library()
                .entries()
                .filter(|entry| entry.game.id.source() == Source::Steam)
                .filter_map(|entry| entry.game.id.key().parse::<u32>().ok())
                .filter(|appid| {
                    words
                        .and_then(|words| words.get(appid))
                        .is_none_or(|word| now().saturating_sub(word.asked) > STEAM_REFRESH)
                })
                .collect()
        };
        for batch in due.chunks(6) {
            std::thread::scope(|scope| {
                for appid in batch {
                    scope.spawn(move || self.ask_steam_word(*appid));
                }
            });
        }
        if !due.is_empty() {
            self.keep_steam_words();
        }
    }
}

/// Starts looking at every game's anti-cheat again, a little after the
/// daemon starts.
pub fn start(service: std::sync::Arc<Service>) {
    let _ = std::thread::Builder::new()
        .name("anti-cheat".into())
        .spawn(move || {
            // The list at once (it needs no sign-in); Steam's word once
            // signed in.
            if let Err(err) = service.refresh_anticheat_list() {
                eprintln!("skiffd: {err}");
            }
            std::thread::sleep(WARM_AFTER);
            service.warm_anti_cheat();
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(status: &str, anticheats: &[&str]) -> Listed {
        Listed {
            name: "Game".into(),
            status: status.into(),
            anticheats: anticheats.iter().map(|name| name.to_string()).collect(),
            store_ids: StoreIds::default(),
        }
    }

    #[test]
    fn a_denied_anti_cheat_on_steam_is_a_ban_risk() {
        let word = SteamWord {
            deck_blocked: Some(true),
            named: vec!["BattleEye".into()],
            kernel: true,
            asked: 0,
        };
        let found = report(
            Some(&listed("Denied", &["BattlEye"])),
            Some(&word),
            &Shipped::default(),
            true,
            false,
        )
        .unwrap();
        assert_eq!(found.systems, ["BattlEye"], "BattleEye is BattlEye");
        assert!(found.kernel);
        assert_eq!(found.linux, AntiCheatLinux::Denied);
        assert_eq!(found.ban_risk, Some(BanRisk::Yes));
        assert_eq!(found.sources, ["AreWeAntiCheatYet", "Steam"]);
    }

    #[test]
    fn vac_is_a_possible_risk_and_epic_games_arent_judged() {
        let vac = report(
            Some(&listed("Supported", &["VAC"])),
            None,
            &Shipped::default(),
            true,
            false,
        )
        .unwrap();
        assert_eq!(vac.ban_risk, Some(BanRisk::Possible));
        // As Steam's store names it.
        let word = SteamWord {
            named: vec!["VAC (Valve Anti-Cheat)".into()],
            ..SteamWord::default()
        };
        let store = report(None, Some(&word), &Shipped::default(), true, false).unwrap();
        assert_eq!(store.systems, ["VAC"]);
        assert_eq!(store.ban_risk, Some(BanRisk::Possible));
        let epic = report(
            Some(&listed("Denied", &["Easy Anti-Cheat"])),
            None,
            &Shipped::default(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(epic.linux, AntiCheatLinux::Denied);
        assert_eq!(epic.ban_risk, None);
    }

    #[test]
    fn beside_steam_s_own_client_there_is_no_ban_risk_unless_linux_is_kept_out() {
        let beside = report(
            Some(&listed("Supported", &["Easy Anti-Cheat"])),
            None,
            &Shipped::default(),
            true,
            true,
        )
        .unwrap();
        assert_eq!(beside.ban_risk, Some(BanRisk::No));
        let denied = report(
            Some(&listed("Denied", &["BattlEye"])),
            None,
            &Shipped::default(),
            true,
            true,
        )
        .unwrap();
        assert_eq!(denied.ban_risk, Some(BanRisk::Yes));
    }

    #[test]
    fn a_game_unlisted_is_known_by_its_files_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("EasyAntiCheat")).unwrap();
        std::fs::write(dir.path().join("EasyAntiCheat/easyanticheat_x64.so"), b"").unwrap();
        let files = shipped(dir.path());
        assert_eq!(files.systems, ["Easy Anti-Cheat"]);
        assert!(files.linux);
        let found = report(None, None, &files, true, false).unwrap();
        assert_eq!(found.linux, AntiCheatLinux::Supported);
        assert_eq!(found.ban_risk, Some(BanRisk::Possible));
        assert_eq!(found.sources, ["Game files"]);
        // Nothing anywhere: no report.
        assert_eq!(report(None, None, &Shipped::default(), true, false), None);
    }

    #[test]
    fn the_list_finds_a_game_by_store_then_name() {
        let mut steam = listed("Supported", &["Easy Anti-Cheat"]);
        steam.name = "Rocket League".into();
        steam.store_ids.steam = Some("252950".into());
        let mut epic = listed("Denied", &["Easy Anti-Cheat"]);
        epic.name = "Fortnite".into();
        epic.store_ids.epic = Some(EpicIds {
            namespace: "fn".into(),
        });
        let list = List::new(vec![steam, epic]);
        assert_eq!(
            list.find(Some(252950), None, "x").unwrap().name,
            "Rocket League"
        );
        assert_eq!(list.find(None, Some("fn"), "x").unwrap().name, "Fortnite");
        assert_eq!(
            list.find(None, None, "Rocket League®").unwrap().name,
            "Rocket League"
        );
        assert!(list.find(None, None, "Unlisted").is_none());
    }
}
