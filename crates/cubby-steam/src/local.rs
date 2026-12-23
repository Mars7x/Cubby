//! The user's own Steam client, if they chose its folder ([`choose`]):
//! where it keeps its games (its library folders) and which are installed
//! (their app manifests). Cubby's Flatpak can't see it until the user grants
//! its folder through the file chooser (decision 0022).

use crate::kv;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// An install of the Steam client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSteam {
    /// Its own folder (where `steamapps` is), as Cubby reaches it.
    pub root: PathBuf,
    /// The same folder as the host knows it, which Steam's own files name:
    /// `root`, unless the folder was granted through the document portal.
    pub host_root: PathBuf,
}

/// The Steam folder the user chose, if any: as Cubby reaches it, and as the
/// host knows it.
static CHOSEN: Mutex<Option<(PathBuf, PathBuf)>> = Mutex::new(None);

/// Uses the Steam folder the user chose (`path`, as Cubby reaches it, and
/// `host`, as the host knows it) instead of looking in the usual places;
/// `None` goes back to looking.
pub fn choose(chosen: Option<(PathBuf, PathBuf)>) {
    *CHOSEN.lock().unwrap_or_else(|p| p.into_inner()) = chosen;
}

/// The Steam client at `root` (known to the host as `host_root`), if Steam
/// keeps its games there.
pub fn at(root: PathBuf, host_root: PathBuf) -> Option<LocalSteam> {
    root.join("steamapps/libraryfolders.vdf")
        .is_file()
        .then_some(LocalSteam { root, host_root })
}

/// A game the Steam client has, from its app manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalGame {
    /// Its app id.
    pub appid: u32,
    /// Its name, as Steam wrote it.
    pub name: String,
    /// Where it's installed.
    pub folder: PathBuf,
    /// Its size on disk, in bytes.
    pub size: u64,
    /// Its build, as Steam numbers them.
    pub build: String,
    /// Fully installed (not still downloading).
    pub installed: bool,
    /// Steam runs it through Proton (it has a Proton prefix).
    pub through_proton: bool,
}

/// The user's own Steam client, the one whose folder they chose; none
/// otherwise. The usual places inside Cubby's Flatpak are its own hidden
/// client's (decision 0023), not the user's.
pub fn find() -> Option<LocalSteam> {
    let (root, host_root) = CHOSEN.lock().unwrap_or_else(|p| p.into_inner()).clone()?;
    at(root, host_root)
}

impl LocalSteam {
    /// The most recently used Steam account's saved launch options for
    /// `appid`, if any. This is read-only and preserves mod loaders,
    /// environment switches and arguments for direct external launches.
    pub fn launch_options(&self, appid: u32) -> Option<String> {
        let userdata = self.root.join("userdata");
        let preferred = std::fs::read_to_string(self.root.join("config/loginusers.vdf"))
            .ok()
            .and_then(|text| kv::parse(&text))
            .and_then(|file| file.block("users").cloned())
            .and_then(|users| {
                users.entries().find_map(|(steam_id, user)| {
                    (user.text("MostRecent") == Some("1"))
                        .then(|| steam_id.parse::<u64>().ok().map(|id| id as u32))
                        .flatten()
                })
            })
            .map(|account| {
                userdata
                    .join(account.to_string())
                    .join("config/localconfig.vdf")
            });
        let files = preferred.into_iter().chain(
            std::fs::read_dir(&userdata)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path().join("config/localconfig.vdf")),
        );
        files.into_iter().find_map(|file| {
            let text = std::fs::read_to_string(file).ok()?;
            let root = kv::parse(&text)?;
            root.block("UserLocalConfigStore")?
                .block("Software")?
                .block("Valve")?
                .block("Steam")?
                .block("apps")?
                .block(&appid.to_string())?
                .text("LaunchOptions")
                .filter(|options| !options.trim().is_empty())
                .map(str::to_owned)
        })
    }

    /// The Proton/compatibility-tool folder Steam has selected for `appid`.
    /// This is read-only: an existing prefix must be run by the same tool
    /// family rather than being upgraded by an unrelated launcher default.
    /// `tools`: the product info of [`COMPAT_TOOLS_APP`], Steam's own list
    /// of its tools, if it could be had.
    pub fn compatibility_tool(&self, appid: u32, tools: Option<&kv::Value>) -> Option<PathBuf> {
        let config = std::fs::read_to_string(self.root.join("config/config.vdf")).ok()?;
        let file = kv::parse(&config)?;
        let steam = file
            .block("InstallConfigStore")?
            .block("Software")?
            .block("Valve")?
            .block("Steam")?;
        let mappings = steam.block("CompatToolMapping")?;
        let mapping = mappings
            .block(&appid.to_string())
            .or_else(|| mappings.block("0"))?;
        let name = mapping.text("name")?;
        self.compatibility_tool_named(name, tools)
    }

    fn compatibility_tool_named(&self, name: &str, tools: Option<&kv::Value>) -> Option<PathBuf> {
        // User-installed tools declare their internal name explicitly.
        let custom = self.root.join("compatibilitytools.d");
        if let Ok(entries) = std::fs::read_dir(custom) {
            for entry in entries.flatten() {
                let folder = entry.path();
                let manifest = std::fs::read_to_string(folder.join("compatibilitytool.vdf")).ok();
                let matches = manifest
                    .as_deref()
                    .and_then(kv::parse)
                    .and_then(|file| file.block("compatibilitytools").cloned())
                    .and_then(|tools| tools.block("compat_tools").cloned())
                    .is_some_and(|tools| tools.block(name).is_some());
                if matches && folder.join("proton").is_file() {
                    return Some(folder);
                }
            }
        }

        // Valve's tools are ordinary Steam apps, which Steam's own list
        // names by their internal name ("proton_9").
        if let Some(app) = tools.and_then(|tools| compat_tool_app(tools, name)) {
            return self
                .app_folder(app)
                .filter(|folder| folder.join("proton").is_file());
        }

        // Workaround: without Steam's list (offline, or Steam wouldn't
        // say), the tool is guessed by its name. The app manifest has the
        // display name ("Proton 9.0") while CompatToolMapping uses the
        // internal one ("proton_9"), so normalized prefixes are compared;
        // "proton_9" may match a "Proton 9.x" it didn't mean. Can go if
        // Steam's list is kept on disk for when Steam can't be reached.
        let wanted = normalized_tool_name(name);
        for library in self.libraries() {
            let steamapps = library.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let file_name = entry.file_name();
                let Some(file_name) = file_name.to_str() else {
                    continue;
                };
                if !(file_name.starts_with("appmanifest_") && file_name.ends_with(".acf")) {
                    continue;
                }
                let Some(manifest) = std::fs::read_to_string(entry.path())
                    .ok()
                    .and_then(|text| kv::parse(&text))
                else {
                    continue;
                };
                let Some(app) = manifest.block("AppState") else {
                    continue;
                };
                let Some((display, install_dir)) = app.text("name").zip(app.text("installdir"))
                else {
                    continue;
                };
                let found = normalized_tool_name(display);
                let same = found == wanted
                    || (wanted.len() >= "proton0".len() && found.starts_with(&wanted));
                let folder = steamapps.join("common").join(install_dir);
                if same && folder.join("proton").is_file() {
                    return Some(folder);
                }
            }
        }
        None
    }

    /// Where app `appid` is installed, from its app manifest in any of
    /// the libraries.
    fn app_folder(&self, appid: u32) -> Option<PathBuf> {
        self.libraries().into_iter().find_map(|library| {
            let steamapps = library.join("steamapps");
            let text =
                std::fs::read_to_string(steamapps.join(format!("appmanifest_{appid}.acf"))).ok()?;
            let file = kv::parse(&text)?;
            let install_dir = file.block("AppState")?.text("installdir")?;
            Some(steamapps.join("common").join(install_dir))
        })
    }

    /// Its library folders, its own first.
    pub fn libraries(&self) -> Vec<PathBuf> {
        let mut found = vec![self.root.clone()];
        let listed = std::fs::read_to_string(self.root.join("steamapps/libraryfolders.vdf"))
            .ok()
            .and_then(|text| kv::parse(&text));
        if let Some(folders) = listed
            .as_ref()
            .and_then(|file| file.block("libraryfolders"))
        {
            for (_, folder) in folders.entries() {
                if let Some(path) = folder.text("path").map(|path| self.here(Path::new(path)))
                    && !found.iter().any(|known| same_folder(known, &path))
                {
                    found.push(path);
                }
            }
        }
        found
    }

    /// Where `host_path`, a path as Steam's own files name it, is for Cubby:
    /// inside the Steam folder, under `root`; elsewhere, as it is.
    fn here(&self, host_path: &Path) -> PathBuf {
        match host_path.strip_prefix(&self.host_root) {
            Ok(rest) => self.root.join(rest),
            Err(_) => host_path.to_owned(),
        }
    }

    /// The games in its library folders.
    pub fn games(&self) -> Vec<LocalGame> {
        let mut games: Vec<LocalGame> = Vec::new();
        for library in self.libraries() {
            let steamapps = library.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                    continue;
                }
                let Some(game) = std::fs::read_to_string(entry.path())
                    .ok()
                    .and_then(|text| read_manifest(&text, &steamapps))
                else {
                    continue;
                };
                if !games.iter().any(|known| known.appid == game.appid) {
                    games.push(game);
                }
            }
        }
        games.sort_by_key(|game| game.appid);
        games
    }
}

/// The app whose product info lists Steam's own compatibility tools
/// ("Steam Play 2.0 Manifests"): `extended/compat_tools`, each tool by its
/// internal name with its app id and other names (`aliases`).
pub const COMPAT_TOOLS_APP: u32 = 891390;

/// The app of the tool Steam calls `name`, in [`COMPAT_TOOLS_APP`]'s
/// product info (`info`, its `appinfo` block): by its internal name, else
/// by one of its aliases.
pub fn compat_tool_app(info: &kv::Value, name: &str) -> Option<u32> {
    let tools = info.block("extended")?.block("compat_tools")?;
    let appid = |tool: &kv::Value| tool.text("appid")?.parse().ok();
    tools.block(name).and_then(appid).or_else(|| {
        tools.entries().find_map(|(_, tool)| {
            tool.text("aliases")?
                .split(',')
                .any(|alias| alias.trim().eq_ignore_ascii_case(name))
                .then(|| appid(tool))
                .flatten()
        })
    })
}

fn normalized_tool_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn read_manifest(text: &str, steamapps: &Path) -> Option<LocalGame> {
    let file = kv::parse(text)?;
    let app = file.block("appstate")?;
    let appid: u32 = app.text("appid")?.parse().ok()?;
    let install_dir = app.text("installdir")?;
    let flags: u32 = app.text("stateflags").unwrap_or("0").parse().unwrap_or(0);
    Some(LocalGame {
        appid,
        name: app.text("name").unwrap_or_default().to_owned(),
        folder: steamapps.join("common").join(install_dir),
        size: app
            .text("sizeondisk")
            .and_then(|size| size.parse().ok())
            .unwrap_or(0),
        build: app.text("buildid").unwrap_or_default().to_owned(),
        // StateFlags 4: fully installed.
        installed: flags & 4 != 0,
        through_proton: steamapps
            .join("compatdata")
            .join(appid.to_string())
            .is_dir(),
    })
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_granted_folder_finds_its_libraries_where_cubby_reaches_them() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("doc/abc123/Steam");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        let host = Path::new("/home/a/.var/app/com.valvesoftware.Steam/data/Steam");
        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"/run/media/a/games\" }} }}",
                host.display()
            ),
        )
        .unwrap();
        let steam = at(root.clone(), host.to_owned()).unwrap();
        assert_eq!(
            steam.libraries(),
            [root, PathBuf::from("/run/media/a/games")]
        );
    }

    /// This computer's Steam: `cargo test -p cubby-steam -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore = "reads this computer's Steam"]
    fn this_computers_steam_is_read() {
        let steam = find().expect("Steam is installed");
        for game in steam.games() {
            println!("{game:?}");
        }
    }

    #[test]
    fn library_folders_and_manifests_are_read() {
        let root = std::env::temp_dir().join(format!("cubby-steam-local-{}", std::process::id()));
        let other = root.join("other");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("steamapps/compatdata/413150")).unwrap();
        std::fs::create_dir_all(other.join("steamapps")).unwrap();
        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} }}",
                root.display(),
                other.display()
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("steamapps/appmanifest_413150.acf"),
            "\"AppState\" { \"appid\" \"413150\" \"name\" \"Stardew Valley\" \"StateFlags\" \"4\" \
             \"installdir\" \"Stardew Valley\" \"SizeOnDisk\" \"691846347\" \"buildid\" \"16826371\" }",
        )
        .unwrap();
        std::fs::write(
            other.join("steamapps/appmanifest_620.acf"),
            "\"AppState\" { \"appid\" \"620\" \"name\" \"Portal 2\" \"StateFlags\" \"1026\" \
             \"installdir\" \"Portal 2\" }",
        )
        .unwrap();
        let steam = LocalSteam {
            host_root: PathBuf::new(),
            root: root.clone(),
        };
        assert_eq!(steam.libraries(), [root.clone(), other.clone()]);
        let games = steam.games();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].appid, 620);
        assert!(!games[0].installed && !games[0].through_proton);
        assert_eq!(games[1].name, "Stardew Valley");
        assert_eq!(
            games[1].folder,
            root.join("steamapps/common/Stardew Valley")
        );
        assert!(games[1].installed && games[1].through_proton);
        assert_eq!(games[1].size, 691_846_347);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn selected_official_and_custom_compatibility_tools_are_resolved() {
        let root = std::env::temp_dir().join(format!("cubby-steam-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::create_dir_all(root.join("steamapps/common/Proton 9.0")).unwrap();
        std::fs::create_dir_all(root.join("compatibilitytools.d/GE-Proton11-1")).unwrap();
        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            "\"libraryfolders\" { }",
        )
        .unwrap();
        std::fs::write(
            root.join("config/config.vdf"),
            "\"InstallConfigStore\" { \"Software\" { \"Valve\" { \"Steam\" { \
             \"CompatToolMapping\" { \"10\" { \"name\" \"proton_9\" } \
             \"20\" { \"name\" \"GE-Proton11-1\" } } } } } }",
        )
        .unwrap();
        std::fs::write(
            root.join("steamapps/appmanifest_2805730.acf"),
            "\"AppState\" { \"name\" \"Proton 9.0\" \"installdir\" \"Proton 9.0\" }",
        )
        .unwrap();
        std::fs::write(root.join("steamapps/common/Proton 9.0/proton"), "").unwrap();
        std::fs::write(
            root.join("compatibilitytools.d/GE-Proton11-1/compatibilitytool.vdf"),
            "\"compatibilitytools\" { \"compat_tools\" { \"GE-Proton11-1\" { } } }",
        )
        .unwrap();
        std::fs::write(root.join("compatibilitytools.d/GE-Proton11-1/proton"), "").unwrap();
        let steam = LocalSteam {
            host_root: PathBuf::new(),
            root: root.clone(),
        };
        assert_eq!(
            steam.compatibility_tool(10, None),
            Some(root.join("steamapps/common/Proton 9.0"))
        );
        assert_eq!(
            steam.compatibility_tool(20, None),
            Some(root.join("compatibilitytools.d/GE-Proton11-1"))
        );
        // Steam's own list, when it's had, picks by app, not by name.
        std::fs::create_dir_all(root.join("steamapps/common/Proton 9.0 (Beta)")).unwrap();
        std::fs::write(root.join("steamapps/common/Proton 9.0 (Beta)/proton"), "").unwrap();
        std::fs::write(
            root.join("steamapps/appmanifest_2805731.acf"),
            "\"AppState\" { \"name\" \"Proton 9.0 (Beta)\" \"installdir\" \"Proton 9.0 (Beta)\" }",
        )
        .unwrap();
        let tools = kv::parse(
            "\"appinfo\" { \"extended\" { \"compat_tools\" { \
             \"proton_9\" { \"appid\" \"2805731\" } } } }",
        )
        .unwrap();
        let tools = tools.block("appinfo").unwrap();
        assert_eq!(
            steam.compatibility_tool(10, Some(tools)),
            Some(root.join("steamapps/common/Proton 9.0 (Beta)"))
        );
        // Listed, but not installed here: none, rather than a guess.
        let elsewhere = kv::parse(
            "\"appinfo\" { \"extended\" { \"compat_tools\" { \
             \"proton_9\" { \"appid\" \"1\" } } } }",
        )
        .unwrap();
        assert_eq!(
            steam.compatibility_tool(10, elsewhere.block("appinfo")),
            None
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn steams_list_names_its_tools_by_internal_name_or_alias() {
        let info = kv::parse(
            r#""appinfo" { "extended" { "compat_tools" {
                "proton_experimental" { "appid" "1493710" "aliases" "proton-experimental,proton-11.0-3RC" }
                "proton_9" { "appid" "2805730" "aliases" "proton-9.0-4pin" }
            } } }"#,
        )
        .unwrap();
        let info = info.block("appinfo").unwrap();
        assert_eq!(compat_tool_app(info, "proton_9"), Some(2805730));
        assert_eq!(compat_tool_app(info, "proton-experimental"), Some(1493710));
        assert_eq!(compat_tool_app(info, "proton_8"), None);
    }

    #[test]
    fn the_most_recent_accounts_launch_options_are_read() {
        let root = std::env::temp_dir().join(format!("cubby-steam-options-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::create_dir_all(root.join("userdata/42/config")).unwrap();
        std::fs::write(
            root.join("config/loginusers.vdf"),
            "\"users\" { \"76561197960265770\" { \"MostRecent\" \"1\" } }",
        )
        .unwrap();
        std::fs::write(
            root.join("userdata/42/config/localconfig.vdf"),
            "\"UserLocalConfigStore\" { \"Software\" { \"Valve\" { \"Steam\" { \
             \"apps\" { \"413150\" { \"LaunchOptions\" \
             \"echo \\\"%command%\\\" | sh\" } } } } } }",
        )
        .unwrap();
        let steam = LocalSteam {
            host_root: PathBuf::new(),
            root: root.clone(),
        };
        assert_eq!(
            steam.launch_options(413150).as_deref(),
            Some("echo \"%command%\" | sh")
        );
        assert_eq!(steam.launch_options(620), None);
        let _ = std::fs::remove_dir_all(root);
    }
}
