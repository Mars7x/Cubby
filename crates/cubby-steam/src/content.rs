//! What an app installs and how it starts, read from its product info
//! ([`crate::pics`]): its depots (pieces of content, each for some systems
//! and a language), its branches (the public one, betas) and the build each
//! is on, and its launch options. A branch behind a code lists its depots
//! only once the code is given ([`crate::pics::private_branch`]).
//!
//! Choosing depots is as Steam's client does: those for the system the game
//! will run on (Windows through Proton, or Linux) or for every system, in
//! the user's language or none, the 64-bit ones where both are offered, and
//! not low-violence editions. DLC's depots (`dlcappid`) are add-ons, and
//! depots shared from another app (Steam's redistributables) aren't the
//! game's.

use crate::kv::Value;
use crate::pics::AppInfo;

/// The branch everyone gets.
pub const PUBLIC: &str = "public";

/// What an app installs, and how it starts, on one branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Content {
    /// Its app id.
    pub appid: u32,
    /// Its install folder's name (`config/installdir`).
    pub install_dir: String,
    /// The branch read.
    pub branch: String,
    /// That branch's build id.
    pub build: String,
    /// Its branches, the public one first, then the newest.
    pub branches: Vec<Branch>,
    /// Its depots.
    pub depots: Vec<Depot>,
    /// Its launch options, in Steam's order.
    pub launches: Vec<Launch>,
}

/// One of an app's branches: the public one, or a beta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branch {
    /// Its name ("public", "beta").
    pub name: String,
    /// What its developer says of it.
    pub description: Option<String>,
    /// Its build id.
    pub build: String,
    /// Only for those given its code.
    pub needs_code: bool,
    /// When it last changed, in Unix seconds.
    pub updated: Option<u64>,
}

/// One depot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Depot {
    /// Its depot id.
    pub id: u32,
    /// The branch's manifest (the public one's where the branch has none
    /// of its own), if the depot has one.
    pub manifest: Option<u64>,
    /// Its files' size.
    pub size: u64,
    /// What downloading it takes.
    pub download: u64,
    /// The systems it's for; empty: every system.
    pub systems: Vec<String>,
    /// `32` or `64`, if it says.
    pub arch: Option<String>,
    /// The processors it's for (`x86`, `arm64`), if it says.
    pub cpu: Option<String>,
    /// The language it's for, if it's for one.
    pub language: Option<String>,
    /// A low-violence edition's.
    pub low_violence: bool,
    /// The DLC it belongs to, if any.
    pub dlc: Option<u32>,
    /// Shared from another app, whose manifest it uses.
    pub from_app: Option<u32>,
}

/// One way the app starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    /// Its program, relative to the install folder (`\` or `/` between
    /// folders).
    pub executable: String,
    /// Its arguments, as one string.
    pub arguments: String,
    /// Where it starts, relative to the install folder.
    pub working_dir: Option<String>,
    /// The systems it's for; empty: every system.
    pub systems: Vec<String>,
    /// `default`, `option1`…, `none`; `None` if it doesn't say.
    pub kind: Option<String>,
    /// `32` or `64`, if it says.
    pub arch: Option<String>,
    /// The processors it's for (`x86`, `arm64`), if it says.
    pub cpu: Option<String>,
    /// Only on this beta branch, if any.
    pub beta: Option<String>,
}

impl Content {
    /// What `info` says of the public branch.
    pub fn of(info: &AppInfo) -> Content {
        Content::of_branch(info, PUBLIC, None)
    }

    /// What `info` says of `branch`. A branch behind a code takes its
    /// depots from `private` (its private depot section).
    pub fn of_branch(info: &AppInfo, branch: &str, private: Option<&Value>) -> Content {
        let app = &info.info;
        let config = app.block("config");
        let depots_block = app.block("depots");
        let branches_block = private
            .and_then(|private| private.block("branches"))
            .into_iter()
            .chain(depots_block.and_then(|depots| depots.block("branches")));
        let mut build = String::new();
        for block in branches_block {
            if let Some(found) = block.block(branch).and_then(|b| b.text("buildid")) {
                build = found.to_owned();
                break;
            }
        }
        let branches = depots_block
            .and_then(|depots| depots.block("branches"))
            .map(read_branches)
            .unwrap_or_default();
        let depots = private
            .into_iter()
            .chain(depots_block)
            .flat_map(|depots| depots.entries())
            .filter_map(|(key, depot)| Some((key.parse::<u32>().ok()?, depot)))
            .fold(Vec::<Depot>::new(), |mut found, (id, depot)| {
                // The private section's depot first; the public one's
                // stands in for a depot the branch doesn't change.
                let read = read_depot(id, depot, branch);
                match found.iter_mut().find(|known| known.id == id) {
                    Some(known) if known.manifest.is_none() => *known = read,
                    Some(_) => {}
                    None => found.push(read),
                }
                found
            });
        let launches = config
            .and_then(|config| config.block("launch"))
            .map(|launch| {
                let mut options: Vec<(u32, Launch)> = launch
                    .entries()
                    .filter_map(|(key, option)| Some((key.parse().ok()?, read_launch(option))))
                    .collect();
                options.sort_by_key(|(key, _)| *key);
                options.into_iter().map(|(_, option)| option).collect()
            })
            .unwrap_or_default();
        Content {
            appid: info.appid,
            install_dir: config
                .and_then(|config| config.text("installdir"))
                .unwrap_or_default()
                .to_owned(),
            branch: branch.to_owned(),
            build,
            branches,
            depots,
            launches,
        }
    }

    /// Whether it has anything for `system` ("windows", "linux").
    pub fn runs_on(&self, system: &str) -> bool {
        self.depots
            .iter()
            .any(|depot| depot.dlc.is_none() && depot.systems.iter().any(|os| os == system))
            || self
                .launches
                .iter()
                .any(|launch| launch.systems.iter().any(|os| os == system))
    }

    /// The game's own depots to install for `system`, in `language`
    /// ("english").
    pub fn depots_for(&self, system: &str, language: &str) -> Vec<&Depot> {
        self.matching(system, language, false, ARM)
    }

    /// The languages its depots for `system` come in, English first, then
    /// by name; English alone where none says.
    pub fn languages(&self, system: &str) -> Vec<String> {
        let mut found: Vec<String> = self
            .depots
            .iter()
            .filter(|depot| depot.dlc.is_none() && depot.manifest.is_some())
            .filter(|depot| depot.systems.is_empty() || depot.systems.iter().any(|os| os == system))
            .filter_map(|depot| depot.language.clone())
            .filter(|language| !language.is_empty() && language != "english")
            .collect();
        found.sort();
        found.dedup();
        found.insert(0, "english".to_owned());
        found
    }

    /// Its DLC's depots for `system`, in `language`: installed with it where
    /// the account owns the DLC (Steam gives a key only then).
    pub fn dlc_depots_for(&self, system: &str, language: &str) -> Vec<&Depot> {
        self.matching(system, language, true, ARM)
    }

    /// Whether what's installed for `system` is a build for ARM: on an ARM
    /// computer (`arm`), a Linux game that has one. A Windows game's isn't
    /// taken: Proton hasn't been seen to run one yet.
    fn arm_build(&self, system: &str, arm: bool) -> bool {
        arm && system == "linux"
            && self.depots.iter().any(|depot| {
                depot.dlc.is_none()
                    && depot.manifest.is_some()
                    && depot.cpu.as_deref() == Some(ARM64)
                    && (depot.systems.is_empty() || depot.systems.iter().any(|os| os == system))
            })
    }

    fn matching(&self, system: &str, language: &str, dlc: bool, arm: bool) -> Vec<&Depot> {
        let arm_build = self.arm_build(system, arm);
        let candidates: Vec<&Depot> = self
            .depots
            .iter()
            .filter(|depot| depot.dlc.is_some() == dlc && depot.from_app.is_none())
            .filter(|depot| depot.manifest.is_some())
            .filter(|depot| depot.systems.is_empty() || depot.systems.iter().any(|os| os == system))
            .filter(|depot| {
                depot
                    .language
                    .as_deref()
                    .is_none_or(|wanted| wanted.is_empty() || wanted == language)
            })
            .filter(|depot| !depot.low_violence)
            .filter(|depot| fits(depot.cpu.as_deref(), arm_build))
            .collect();
        let has_64 = candidates
            .iter()
            .any(|depot| depot.arch.as_deref() == Some("64"));
        candidates
            .into_iter()
            .filter(|depot| !(has_64 && depot.arch.as_deref() == Some("32")))
            .collect()
    }

    /// How it may start on `system`, best first: the default options
    /// before the others, and of those the 64-bit before the 32-bit. The
    /// first whose program was installed is the one.
    pub fn launches_for(&self, system: &str) -> Vec<&Launch> {
        self.launches_on(system, ARM)
    }

    fn launches_on(&self, system: &str, arm: bool) -> Vec<&Launch> {
        let arm_build = self.arm_build(system, arm);
        let mut matching: Vec<&Launch> = self
            .launches
            .iter()
            .filter(|launch| {
                launch
                    .beta
                    .as_deref()
                    .is_none_or(|beta| beta == self.branch)
                    && !launch.executable.is_empty()
                    && (launch.systems.is_empty() || launch.systems.iter().any(|os| os == system))
                    && fits(launch.cpu.as_deref(), arm_build)
            })
            .collect();
        // "default" first; then those without a type, or "none", which
        // Steam starts all the same (a game's only option is often "none");
        // then the optional ones; tools (an editor, a server, VR) last.
        let rank = |launch: &Launch| {
            let kind = match launch.kind.as_deref() {
                Some("default") => 0,
                None | Some("none") => 1,
                Some(kind) if kind.starts_with("option") => 2,
                _ => 3,
            };
            let arch = match launch.arch.as_deref() {
                Some("64") => 0,
                None => 1,
                _ => 2,
            };
            // An ARM build's own option before those that don't say.
            (launch.cpu.as_deref() != Some(ARM64), kind, arch)
        };
        // Stable: Steam's order among equals.
        matching.sort_by_key(|launch| rank(launch));
        matching
    }
}

/// Whether this is an ARM computer, where a game's ARM build is taken.
const ARM: bool = cfg!(target_arch = "aarch64");

/// How Steam names ARM's processors (`oscpu`).
const ARM64: &str = "arm64";

/// Whether something for `cpu` belongs to the build taken: the ARM one, or
/// the x86 one. What doesn't say belongs to both.
fn fits(cpu: Option<&str>, arm_build: bool) -> bool {
    cpu.is_none_or(|cpu| (cpu == ARM64) == arm_build)
}

fn systems(list: Option<&str>) -> Vec<String> {
    list.unwrap_or_default()
        .split(',')
        .map(|os| os.trim().to_lowercase())
        .filter(|os| !os.is_empty())
        .collect()
}

/// The branches, the public one first, then the most recently changed.
fn read_branches(block: &Value) -> Vec<Branch> {
    let mut branches: Vec<Branch> = block
        .entries()
        .map(|(name, branch)| Branch {
            name: name.to_owned(),
            description: branch
                .text("description")
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned),
            build: branch.text("buildid").unwrap_or_default().to_owned(),
            needs_code: branch.text("pwdrequired") == Some("1"),
            updated: branch.text("timeupdated").and_then(|at| at.parse().ok()),
        })
        .collect();
    branches.sort_by_key(|branch| {
        (
            branch.name != PUBLIC,
            std::cmp::Reverse(branch.updated.unwrap_or(0)),
        )
    });
    branches
}

/// A depot's manifest on `branch` (gid, size, download): `"public" { "gid"
/// … "size" … }`, or once `"public" "gid"`.
fn manifest_on(depot: &Value, branch: &str) -> Option<(Option<u64>, Option<u64>, Option<u64>)> {
    let manifests = depot.block("manifests")?;
    match manifests.block(branch) {
        Some(found) => Some((
            found.text("gid").and_then(|gid| gid.parse().ok()),
            found.text("size").and_then(|size| size.parse().ok()),
            found.text("download").and_then(|size| size.parse().ok()),
        )),
        None => manifests
            .text(branch)
            .map(|gid| (gid.parse().ok(), None, None)),
    }
}

fn read_depot(id: u32, depot: &Value, branch: &str) -> Depot {
    let config = depot.block("config");
    let text = |key: &str| config.and_then(|config| config.text(key));
    // The branch's own manifest, or the public one's where it has none.
    let (manifest, size, download) = manifest_on(depot, branch)
        .filter(|(gid, _, _)| gid.is_some())
        .or_else(|| manifest_on(depot, PUBLIC))
        .unwrap_or((None, None, None));
    Depot {
        id,
        manifest,
        size: size
            .or_else(|| depot.text("maxsize").and_then(|size| size.parse().ok()))
            .unwrap_or(0),
        download: download.unwrap_or(0),
        systems: systems(text("oslist")),
        arch: text("osarch")
            .filter(|arch| !arch.is_empty())
            .map(str::to_owned),
        cpu: text("oscpu")
            .filter(|cpu| !cpu.is_empty())
            .map(str::to_lowercase),
        language: text("language")
            .filter(|language| !language.is_empty())
            .map(str::to_owned),
        low_violence: text("lowviolence") == Some("1"),
        dlc: depot.text("dlcappid").and_then(|app| app.parse().ok()),
        from_app: depot.text("depotfromapp").and_then(|app| app.parse().ok()),
    }
}

fn read_launch(option: &Value) -> Launch {
    let config = option.block("config");
    Launch {
        executable: option.text("executable").unwrap_or_default().to_owned(),
        arguments: option.text("arguments").unwrap_or_default().to_owned(),
        working_dir: option
            .text("workingdir")
            .filter(|dir| !dir.is_empty())
            .map(str::to_owned),
        systems: systems(config.and_then(|config| config.text("oslist"))),
        kind: option.text("type").map(str::to_owned),
        arch: config
            .and_then(|config| config.text("osarch"))
            .filter(|arch| !arch.is_empty())
            .map(str::to_owned),
        cpu: config
            .and_then(|config| config.text("oscpu"))
            .filter(|cpu| !cpu.is_empty())
            .map(str::to_lowercase),
        beta: config
            .and_then(|config| config.text("betakey"))
            .filter(|beta| !beta.is_empty())
            .map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content() -> Content {
        let text = r#""appinfo" {
            "appid" "100"
            "config" {
                "installdir" "Night Orchard"
                "launch" {
                    "1" { "executable" "orchard.x86" "type" "default" "config" { "oslist" "linux" "osarch" "32" } }
                    "3" { "executable" "orchard.x86_64" "type" "default" "config" { "oslist" "linux" "osarch" "64" } }
                    "0" { "executable" "bin\Orchard.exe" "arguments" "-dx12" "type" "default" "config" { "oslist" "windows" } }
                    "2" { "executable" "Editor.exe" "type" "option1" "config" { "oslist" "windows" } }
                }
            }
            "depots" {
                "101" { "config" { "oslist" "windows" "osarch" "64" } "manifests" { "public" { "gid" "11" "size" "1000" "download" "400" } } }
                "102" { "config" { "oslist" "windows" "osarch" "32" } "manifests" { "public" "12" } }
                "103" { "config" { "oslist" "linux" } "manifests" { "public" { "gid" "13" } } }
                "104" { "manifests" { "public" { "gid" "14" } } }
                "105" { "config" { "language" "german" } "manifests" { "public" { "gid" "15" } } }
                "106" { "dlcappid" "200" "manifests" { "public" { "gid" "16" } } }
                "107" { "config" { "oslist" "windows" } "manifests" { "public" { "gid" "17" } "beta" { "gid" "27" } } }
                "228988" { "depotfromapp" "228980" }
                "branches" {
                    "public" { "buildid" "777" "timeupdated" "100" }
                    "old" { "buildid" "600" "timeupdated" "50" }
                    "beta" { "buildid" "800" "description" "Beta for 2.0" "timeupdated" "200" }
                    "secret" { "buildid" "900" "pwdrequired" "1" }
                }
            }
        }"#;
        let info = crate::kv::parse(text)
            .unwrap()
            .block("appinfo")
            .unwrap()
            .clone();
        Content::of(&AppInfo { appid: 100, info })
    }

    #[test]
    fn the_depots_for_a_system_and_language_are_chosen() {
        let content = content();
        assert_eq!(content.install_dir, "Night Orchard");
        assert_eq!(content.build, "777");
        let ids = |system| {
            content
                .depots_for(system, "english")
                .iter()
                .map(|depot| depot.id)
                .collect::<Vec<_>>()
        };
        // The 64-bit Windows depot over the 32-bit one, and the one for
        // every system; not German, DLC or Steam's shared one.
        assert_eq!(ids("windows"), [101, 104, 107]);
        assert_eq!(ids("linux"), [103, 104]);
        let dlc: Vec<u32> = content
            .dlc_depots_for("windows", "english")
            .iter()
            .map(|depot| depot.id)
            .collect();
        assert_eq!(dlc, [106]);
        let windows = &content.depots[0];
        assert_eq!(
            (windows.manifest, windows.size, windows.download),
            (Some(11), 1000, 400)
        );
        assert_eq!(content.depots[1].manifest, Some(12));
        assert!(content.runs_on("linux") && content.runs_on("windows"));
        // Its files come in English and German.
        assert_eq!(content.languages("windows"), ["english", "german"]);
    }

    #[test]
    fn a_branch_has_its_own_build_and_manifests() {
        let public = content();
        let names: Vec<&str> = public.branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["public", "beta", "old", "secret"]);
        assert_eq!(
            public.branches[1].description.as_deref(),
            Some("Beta for 2.0")
        );
        assert!(public.branches[3].needs_code);
        let info = AppInfo {
            appid: 100,
            info: crate::kv::parse(r#""appinfo" { "depots" {
                "107" { "manifests" { "public" { "gid" "17" } "beta" { "gid" "27" } } }
                "108" { "manifests" { "public" { "gid" "18" } } }
                "branches" { "public" { "buildid" "777" } "beta" { "buildid" "800" } "secret" { "buildid" "900" "pwdrequired" "1" } }
            } }"#)
            .unwrap()
            .block("appinfo")
            .unwrap()
            .clone(),
        };
        let beta = Content::of_branch(&info, "beta", None);
        assert_eq!(beta.build, "800");
        // The branch's manifest where it has one; the public one's where not.
        assert_eq!(beta.depots[0].manifest, Some(27));
        assert_eq!(beta.depots[1].manifest, Some(18));
        // A branch behind a code: its depots from its private section.
        let private = crate::kv::parse(
            r#""depots" {
            "107" { "manifests" { "secret" { "gid" "37" } } }
        }"#,
        )
        .unwrap()
        .block("depots")
        .unwrap()
        .clone();
        let secret = Content::of_branch(&info, "secret", Some(&private));
        assert_eq!(secret.build, "900");
        assert_eq!(secret.depots[0].manifest, Some(37));
        assert_eq!(secret.depots[1].manifest, Some(18));
    }

    #[test]
    fn the_default_launch_for_a_system_is_chosen() {
        let content = content();
        let windows = content.launches_for("windows")[0];
        assert_eq!(windows.executable, r"bin\Orchard.exe");
        assert_eq!(windows.arguments, "-dx12");
        // The 64-bit build before the 32-bit one Steam listed first.
        let linux: Vec<&str> = content
            .launches_for("linux")
            .iter()
            .map(|launch| launch.executable.as_str())
            .collect();
        assert_eq!(linux, ["orchard.x86_64", "orchard.x86"]);
    }

    #[test]
    fn a_launch_option_of_type_none_still_starts_the_game() {
        let info = AppInfo {
            appid: 1462040,
            info: crate::kv::parse(r#""appinfo" { "config" { "launch" {
                "0" { "executable" "ff7remake.exe" "type" "none" "config" { "oslist" "windows" "osarch" "64" } }
                "1" { "executable" "Editor.exe" "type" "editor" "config" { "oslist" "windows" } }
            } } }"#)
            .unwrap()
            .block("appinfo")
            .unwrap()
            .clone(),
        };
        let content = Content::of(&info);
        let order: Vec<&str> = content
            .launches_for("windows")
            .iter()
            .map(|launch| launch.executable.as_str())
            .collect();
        assert_eq!(order, ["ff7remake.exe", "Editor.exe"]);
    }

    #[test]
    fn an_arm_build_is_taken_on_arm_alone() {
        let text = r#""appinfo" {
            "config" { "launch" {
                "0" { "executable" "game.x86_64" "type" "default" "config" { "oslist" "linux" "osarch" "64" "oscpu" "x86" } }
                "1" { "executable" "game.arm64" "type" "default" "config" { "oslist" "linux" "osarch" "64" "oscpu" "arm64" } }
                "2" { "executable" "game.exe" "type" "default" "config" { "oslist" "windows" } }
            } }
            "depots" {
                "101" { "manifests" { "public" { "gid" "11" } } }
                "102" { "config" { "oslist" "linux" "osarch" "64" "oscpu" "x86" } "manifests" { "public" { "gid" "12" } } }
                "103" { "config" { "oslist" "linux" "osarch" "64" "oscpu" "arm64" } "manifests" { "public" { "gid" "13" } } }
                "104" { "config" { "oslist" "windows" } "manifests" { "public" { "gid" "14" } } }
            }
        }"#;
        let content = Content::of(&AppInfo {
            appid: 100,
            info: crate::kv::parse(text)
                .unwrap()
                .block("appinfo")
                .unwrap()
                .clone(),
        });
        let depots = |system: &str, arm: bool| -> Vec<u32> {
            let found = content.matching(system, "english", false, arm);
            found.iter().map(|depot| depot.id).collect()
        };
        assert_eq!(depots("linux", true), [101, 103]);
        assert_eq!(depots("linux", false), [101, 102]);
        assert_eq!(depots("windows", true), [101, 104]);
        let starts = |arm: bool| content.launches_on("linux", arm)[0].executable.clone();
        assert_eq!(starts(true), "game.arm64");
        assert_eq!(starts(false), "game.x86_64");
    }
}
