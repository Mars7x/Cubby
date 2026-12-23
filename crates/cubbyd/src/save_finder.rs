//! Where games keep their saves when their service doesn't say, from
//! Ludusavi's manifest (decision 0020): a community list of save locations
//! for some 50,000 games, compiled from PCGamingWiki, under MIT.
//!
//! The list is 17 MB of YAML (2.3 MB to download, compressed). It's
//! fetched weekly, asking whether it changed (its ETag), and kept in the
//! cache folder; only the library's games' entries are ever parsed, found by
//! their titles in one pass over its lines, and kept as a small index
//! (`ludusavi/index.json`). Nothing about the user goes anywhere: only the
//! public file is fetched.
//!
//! A game's save folder is the list's save paths for how it runs (Windows,
//! in its Proton prefix, or Linux) resolved on disk, the first that exists.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Ludusavi's manifest, as its README says to fetch it.
const MANIFEST_URL: &str = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/refs/heads/data/data/manifest.yaml";
/// How often to ask whether it changed.
const REFRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// One save path from the list, and when it applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rule {
    /// The path, with the list's placeholders (`<winDocuments>/Game`).
    pub(crate) path: String,
    /// The systems it's for; any, if empty.
    #[serde(default)]
    pub(crate) os: Vec<String>,
    /// The stores it's for (`steam`, `epic`); any, if empty.
    #[serde(default)]
    pub(crate) stores: Vec<String>,
}

/// What's kept of the list: the library's games' save paths, by title as
/// [`normalise`]d, and every title looked for (found or not).
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Index {
    pub(crate) games: BTreeMap<String, Vec<Rule>>,
    pub(crate) looked_for: BTreeSet<String>,
}

/// A title as the list is matched by: letters and digits only, lower case,
/// without trademark signs ("Rocket League®" is "rocketleague").
pub(crate) fn normalise(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn folder(cache: &Path) -> PathBuf {
    cache.join("ludusavi")
}

/// The index kept in `data`, if any.
pub(crate) fn index(data: &Path) -> Index {
    std::fs::read(folder(data).join("index.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Whether the list is due to be asked about again (or was never fetched).
pub(crate) fn stale(data: &Path) -> bool {
    std::fs::metadata(folder(data).join("manifest.yaml"))
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_none_or(|age| age > REFRESH)
}

/// Fetches the list if it changed since last time; whether it did.
pub(crate) fn fetch(data: &Path) -> Result<bool, String> {
    let folder = folder(data);
    std::fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
    let manifest = folder.join("manifest.yaml");
    let etag_file = folder.join("etag");
    let etag = std::fs::read_to_string(&etag_file)
        .ok()
        .filter(|_| manifest.exists());
    let mut request = ureq::get(MANIFEST_URL);
    if let Some(etag) = &etag {
        request = request.header("If-None-Match", etag.trim());
    }
    let mut reply = request
        .call()
        .map_err(|err| format!("couldn't fetch Ludusavi's list: {err}"))?;
    if reply.status() == 304 {
        // Unchanged: it counts as fresh for another week.
        let _ = std::fs::File::options()
            .append(true)
            .open(&manifest)
            .and_then(|file| file.set_modified(SystemTime::now()));
        return Ok(false);
    }
    let new_etag = reply
        .headers()
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = reply
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|err| format!("couldn't read Ludusavi's list: {err}"))?;
    crate::disk::write_atomically(&manifest, &body).map_err(|err| err.to_string())?;
    if let Some(etag) = new_etag {
        let _ = std::fs::write(&etag_file, etag);
    }
    Ok(true)
}

/// Builds the index for `titles` from the kept list, and keeps it.
pub(crate) fn build_index(data: &Path, titles: &[String]) -> Result<Index, String> {
    let file = std::fs::File::open(folder(data).join("manifest.yaml"))
        .map_err(|err| format!("Ludusavi's list isn't here yet: {err}"))?;
    let wanted: BTreeSet<String> = titles.iter().map(|title| normalise(title)).collect();
    let mut found = extract(std::io::BufReader::new(file), &wanted)?;
    // An entry that's another's alias: its saves are the other's.
    let aliases: BTreeSet<String> = found
        .values()
        .filter_map(|entry| entry.alias.as_deref().map(normalise))
        .filter(|alias| !found.contains_key(alias))
        .collect();
    if !aliases.is_empty() {
        let file = std::fs::File::open(folder(data).join("manifest.yaml"))
            .map_err(|err| err.to_string())?;
        found.extend(extract(std::io::BufReader::new(file), &aliases)?);
    }
    let rules = |entry: &Entry| -> Vec<Rule> {
        entry
            .files
            .iter()
            .flatten()
            .filter(|(_, file)| file.tags.iter().any(|tag| tag == "save"))
            .map(|(path, file)| Rule {
                path: path.clone(),
                os: file
                    .when
                    .iter()
                    .filter_map(|when| when.os.clone())
                    .collect(),
                stores: file
                    .when
                    .iter()
                    .filter_map(|when| when.store.clone())
                    .collect(),
            })
            .collect()
    };
    let mut index = Index {
        games: BTreeMap::new(),
        looked_for: wanted.clone(),
    };
    for title in &wanted {
        let Some(entry) = found.get(title) else {
            continue;
        };
        let entry = entry
            .alias
            .as_deref()
            .and_then(|alias| found.get(&normalise(alias)))
            .unwrap_or(entry);
        let saves = rules(entry);
        if !saves.is_empty() {
            index.games.insert(title.clone(), saves);
        }
    }
    let bytes = serde_json::to_vec(&index).map_err(|err| err.to_string())?;
    crate::disk::write_atomically(&folder(data).join("index.json"), &bytes)
        .map_err(|err| err.to_string())?;
    Ok(index)
}

/// One game's entry in the list, as much as Cubby reads.
#[derive(Debug, Default, Deserialize)]
struct Entry {
    #[serde(default)]
    files: Option<BTreeMap<String, File>>,
    #[serde(default)]
    alias: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    when: Vec<When>,
}

#[derive(Debug, Default, Deserialize)]
struct When {
    #[serde(default)]
    os: Option<String>,
    #[serde(default)]
    store: Option<String>,
}

/// The entries in `list` whose titles are `wanted`, in one pass: each
/// game is a key at the start of a line with its entry indented beneath,
/// so only those games' lines are parsed.
fn extract(
    list: impl BufRead,
    wanted: &BTreeSet<String>,
) -> Result<BTreeMap<String, Entry>, String> {
    let mut found = BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    let finish = |current: Option<(String, String)>, found: &mut BTreeMap<String, Entry>| {
        if let Some((title, text)) = current
            && let Ok(mut parsed) = serde_norway::from_str::<BTreeMap<String, Entry>>(&text)
            && let Some(entry) = parsed.pop_first().map(|(_, entry)| entry)
        {
            found.insert(title, entry);
        }
    };
    for line in list.lines() {
        let line = line.map_err(|err| err.to_string())?;
        let top = !line.starts_with([' ', '\t', '#', '-']) && !line.is_empty();
        if top {
            finish(current.take(), &mut found);
            let key = line.trim_end().trim_end_matches(':');
            let key = key
                .strip_prefix('"')
                .and_then(|key| key.strip_suffix('"'))
                .or_else(|| {
                    key.strip_prefix('\'')
                        .and_then(|key| key.strip_suffix('\''))
                })
                .unwrap_or(key);
            let title = normalise(key);
            if wanted.contains(&title) {
                current = Some((title, format!("{line}\n")));
            }
        } else if let Some((_, text)) = &mut current {
            text.push_str(&line);
            text.push('\n');
        }
    }
    finish(current, &mut found);
    Ok(found)
}

/// How a game runs, for placing the list's paths.
pub(crate) struct Running<'a> {
    /// Its Proton prefix, if it runs through Proton (a Windows game).
    pub(crate) prefix: Option<&'a Path>,
    /// Its install folder.
    pub(crate) install: Option<&'a Path>,
    /// The user's home folder.
    pub(crate) home: &'a Path,
    /// Where native games keep data and settings: the XDG folders they're
    /// given. The Flatpak moves these into the app's own folder while HOME
    /// stays (decision 0022).
    pub(crate) data_home: &'a Path,
    pub(crate) config_home: &'a Path,
    /// Its store, as the list names them (`epic`); `None` for a game the
    /// user added, which no store-only path is for.
    pub(crate) store: Option<&'a str>,
}

/// A folder a game's saves are in, and which of its files they are:
/// `None`, all of them (the list names the folder); else those named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) folder: PathBuf,
    pub(crate) files: Option<Vec<String>>,
}

/// Where `rules` put a game's saves, as it runs: each folder that exists,
/// the most specific first, with the files in it that are saves.
pub(crate) fn save_folders(rules: &[Rule], running: &Running<'_>) -> Vec<Found> {
    let windows = running.prefix.is_some();
    let os = if windows { "windows" } else { "linux" };
    let mut found: Vec<Found> = Vec::new();
    for rule in rules {
        if !rule.os.is_empty() && !rule.os.iter().any(|wanted| wanted == os) {
            continue;
        }
        if !rule.stores.is_empty()
            && !running
                .store
                .is_some_and(|store| rule.stores.iter().any(|wanted| wanted == store))
        {
            continue;
        }
        let Some(pattern) = placed(&rule.path, running) else {
            continue;
        };
        for path in expand(&pattern, windows) {
            let (folder, file) = if path.is_dir() {
                (path, None)
            } else {
                let Some(parent) = path.parent() else {
                    continue;
                };
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
                (parent.to_owned(), name)
            };
            match found.iter_mut().find(|known| known.folder == folder) {
                // The whole folder already, or now.
                Some(known) => match (&mut known.files, file) {
                    (Some(files), Some(file)) => {
                        if !files.contains(&file) {
                            files.push(file);
                        }
                    }
                    (files, None) => *files = None,
                    (None, Some(_)) => {}
                },
                None => found.push(Found {
                    folder,
                    files: file.map(|file| vec![file]),
                }),
            }
        }
    }
    // The deepest first: a game's own folder before one it shares.
    found.sort_by_key(|known| std::cmp::Reverse(known.folder.components().count()));
    found
}

/// `path` with its placeholders put in place for how the game runs, as a
/// pattern (`*` for what Cubby can't know, an account's id); `None` if it
/// names a place that doesn't apply (a Windows folder for a Linux game, a
/// store's own folder).
fn placed(path: &str, running: &Running<'_>) -> Option<String> {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('>')? + start;
        let name = &rest[start + 1..end];
        rest = &rest[end + 1..];
        let user = running
            .prefix
            .map(|prefix| prefix.join("drive_c/users/steamuser"));
        let windows = |under: &str| user.as_ref().map(|user| user.join(under));
        let value: PathBuf = match name {
            "base" => running.install?.to_owned(),
            "game" => PathBuf::from(running.install?.file_name()?),
            "home" => match &user {
                Some(user) => user.clone(),
                None => running.home.to_owned(),
            },
            "winAppData" => windows("AppData/Roaming")?,
            "winLocalAppData" => windows("AppData/Local")?,
            "winLocalAppDataLow" => windows("AppData/LocalLow")?,
            "winDocuments" => windows("Documents")?,
            "winPublic" => running.prefix?.join("drive_c/users/Public"),
            "winProgramData" => running.prefix?.join("drive_c/ProgramData"),
            "winDir" => running.prefix?.join("drive_c/windows"),
            "xdgData" if user.is_none() => running.data_home.to_owned(),
            "xdgConfig" if user.is_none() => running.config_home.to_owned(),
            "osUserName" => PathBuf::from(if user.is_some() {
                "steamuser".to_owned()
            } else {
                running.home.file_name()?.to_string_lossy().into_owned()
            }),
            "storeUserId" | "storeGameId" => PathBuf::from("*"),
            // A store's own folder (`<root>`), or a place on the other
            // system.
            _ => return None,
        };
        out.push_str(&value.to_string_lossy());
    }
    out.push_str(rest);
    Some(out)
}

/// The paths on disk matching `pattern` (`*` and `?` within a part of it;
/// `**` any depth is taken as one part), matching names regardless of case
/// on Windows, as Windows does.
fn expand(pattern: &str, windows: bool) -> Vec<PathBuf> {
    let mut found = vec![PathBuf::from("/")];
    for part in pattern.split('/').filter(|part| !part.is_empty()) {
        let mut next = Vec::new();
        for at in &found {
            let plain = !part.contains(['*', '?']);
            if plain && !windows {
                let path = at.join(part);
                if path.exists() {
                    next.push(path);
                }
                continue;
            }
            let Ok(entries) = std::fs::read_dir(at) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let matches = if plain {
                    name.eq_ignore_ascii_case(part)
                } else {
                    glob(part, &name, windows)
                };
                if matches {
                    next.push(entry.path());
                }
            }
        }
        found = next;
        if found.is_empty() {
            break;
        }
        // A pattern can't make a folder too large to look through.
        found.truncate(64);
    }
    found
}

/// Whether `name` matches `pattern` (`*` any run, `?` one character).
fn glob(pattern: &str, name: &str, ignore_case: bool) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) = if ignore_case {
        (
            pattern.to_lowercase().chars().collect(),
            name.to_lowercase().chars().collect(),
        )
    } else {
        (pattern.chars().collect(), name.chars().collect())
    };
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((star_p, star_n)) = star {
            p = star_p + 1;
            n = star_n + 1;
            star = Some((star_p, star_n + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Keeps Ludusavi's list current: fetched when it's a week old (if it
/// changed), and the library's games looked up in it again then.
pub fn start(service: std::sync::Arc<crate::Service>) {
    let service = std::sync::Arc::downgrade(&service);
    let _ = std::thread::Builder::new()
        .name("save-finder".into())
        .spawn(move || {
            loop {
                let Some(live) = service.upgrade() else {
                    return;
                };
                if let Some(data) = live.cache().map(std::path::Path::to_path_buf)
                    && stale(&data)
                {
                    match fetch(&data) {
                        Ok(true) => {
                            let titles: Vec<String> = live
                                .library()
                                .games()
                                .map(|game| game.title.clone())
                                .collect();
                            if let Err(err) = build_index(&data, &titles) {
                                eprintln!("cubbyd: couldn't read Ludusavi's list: {err}");
                            }
                        }
                        Ok(false) => {}
                        Err(err) => eprintln!("cubbyd: {err}"),
                    }
                }
                drop(live);
                std::thread::sleep(Duration::from_secs(6 * 60 * 60));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"Celeste:
  files:
    <xdgData>/Celeste/Saves:
      tags:
        - save
      when:
        - os: linux
    <winLocalAppData>/Celeste/Saves:
      tags:
        - save
      when:
        - os: windows
    <base>/Settings.ini:
      tags:
        - config
"Rocket League®":
  files:
    <winDocuments>/My Games/Rocket League/TAGame/SaveData:
      tags:
        - save
      when:
        - os: windows
    <root>/userdata/<storeUserId>/252950/remote:
      tags:
        - save
      when:
        - store: steam
Other Game:
  alias: Celeste
"#;

    #[test]
    fn only_the_wanted_games_are_read_and_aliases_followed() {
        let wanted = ["celeste".to_owned(), "rocketleague".to_owned()].into();
        let found = extract(LIST.as_bytes(), &wanted).unwrap();
        assert_eq!(found.len(), 2);
        let celeste = found["celeste"].files.as_ref().unwrap();
        assert_eq!(celeste.len(), 3);
        assert_eq!(normalise("Rocket League®"), "rocketleague");
        let other = extract(LIST.as_bytes(), &["othergame".to_owned()].into()).unwrap();
        assert_eq!(other["othergame"].alias.as_deref(), Some("Celeste"));
    }

    #[test]
    fn paths_are_placed_for_how_the_game_runs() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        let prefix = folder.path().join("prefix");
        let saves =
            prefix.join("drive_c/users/steamuser/Documents/My Games/rocket league/TAGame/SaveData");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::create_dir_all(home.join(".local/share/Celeste/Saves")).unwrap();
        let rules = |os: &str, path: &str, stores: &[&str]| Rule {
            path: path.into(),
            os: if os.is_empty() {
                vec![]
            } else {
                vec![os.into()]
            },
            stores: stores.iter().map(|store| (*store).into()).collect(),
        };
        let rocket = [
            rules(
                "windows",
                "<winDocuments>/My Games/Rocket League/TAGame/SaveData",
                &[],
            ),
            rules(
                "",
                "<root>/userdata/<storeUserId>/252950/remote",
                &["steam"],
            ),
        ];
        // Through Proton: the prefix's Documents, matched regardless of case.
        let through_proton = Running {
            prefix: Some(&prefix),
            install: None,
            home: &home,
            data_home: &home.join(".local/share"),
            config_home: &home.join(".config"),
            store: Some("epic"),
        };
        let folders = |found: Vec<Found>| -> Vec<PathBuf> {
            found.into_iter().map(|found| found.folder).collect()
        };
        assert_eq!(
            folders(save_folders(&rocket, &through_proton)),
            std::slice::from_ref(&saves)
        );
        // A Linux game: the home folder's, and no Windows paths.
        let celeste = [
            rules("linux", "<xdgData>/Celeste/Saves", &[]),
            rules("windows", "<winLocalAppData>/Celeste/Saves", &[]),
        ];
        let native = Running {
            prefix: None,
            install: None,
            home: &home,
            data_home: &home.join(".local/share"),
            config_home: &home.join(".config"),
            store: None,
        };
        assert_eq!(
            folders(save_folders(&celeste, &native)),
            [home.join(".local/share/Celeste/Saves")]
        );
        // A file named, in the game's own folder: that file, not the folder.
        let install = folder.path().join("Sludge Life");
        std::fs::create_dir_all(install.join("data")).unwrap();
        std::fs::write(install.join("save.txt"), "x").unwrap();
        std::fs::write(install.join("game.exe"), "x").unwrap();
        let sludge = [rules("windows", "<base>/save.txt", &[])];
        let installed = Running {
            prefix: Some(&prefix),
            install: Some(&install),
            home: &home,
            data_home: &home.join(".local/share"),
            config_home: &home.join(".config"),
            store: Some("epic"),
        };
        assert_eq!(
            save_folders(&sludge, &installed),
            [Found {
                folder: install.clone(),
                files: Some(vec!["save.txt".into()]),
            }]
        );
        assert!(save_folders(&rocket, &native).is_empty());
    }

    #[test]
    fn globs_match_within_a_part() {
        assert!(glob("*.sav", "slot1.sav", false));
        assert!(glob("Slot?", "slot1", true));
        assert!(!glob("Slot?", "slot1", false));
        assert!(glob("*", "anything", false));
    }
}
