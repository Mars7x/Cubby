//! Cubby's Flatpak sandbox: its app ID, its shared runtime folder, and what
//! it lets Cubby reach (decision 0022).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Cubby's Flatpak app ID.
pub const APP_ID: &str = "io.github.Mars7x.Cubby";

/// The command that lets Cubby's Flatpak start other Flatpaks, for the user
/// to run.
pub const LET_START_FLATPAKS: &str =
    "flatpak override --user --talk-name=org.freedesktop.Flatpak io.github.Mars7x.Cubby";

/// The bus name that lets an app run programs on the host.
pub const HOST_NAME: &str = "org.freedesktop.Flatpak";

/// Where Flatpak describes the sandbox to the app inside it.
const FLATPAK_INFO: &str = "/.flatpak-info";

/// The sandbox Cubby runs in, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sandbox {
    /// The folders granted beyond the app's own: `filesystems=` in the
    /// sandbox's description (`/run/media`, `~/Games/Cubby:create`…), each
    /// without its `:ro`/`:create` suffix. Grants the user added with
    /// `flatpak override` are among them.
    pub filesystems: Vec<String>,
    /// The session-bus names it may talk to (`[Session Bus Policy]`),
    /// grants the user added among them.
    pub talks_to: Vec<String>,
    /// The runtime's branch (`26.08`), which its extensions must match.
    pub runtime_branch: Option<String>,
}

/// The sandbox Cubby runs in; `None` outside it (tests). Read once.
pub fn sandbox() -> Option<&'static Sandbox> {
    static SANDBOX: OnceLock<Option<Sandbox>> = OnceLock::new();
    SANDBOX
        .get_or_init(|| {
            let info = std::fs::read_to_string(FLATPAK_INFO).ok()?;
            Some(Sandbox::from_info(&info))
        })
        .as_ref()
}

impl Sandbox {
    /// The sandbox a description in `/.flatpak-info`'s format (a keyfile)
    /// gives: also what `flatpak info --show-permissions` prints.
    pub fn from_info(info: &str) -> Sandbox {
        let mut section = "";
        let mut filesystems = Vec::new();
        let mut talks_to = Vec::new();
        let mut runtime_branch = None;
        for line in info.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name;
            } else if section == "Session Bus Policy"
                && let Some((name, policy)) = line.split_once('=')
                && matches!(policy, "talk" | "own")
            {
                talks_to.push(name.to_owned());
            } else if section == "Application"
                && let Some(runtime) = line.strip_prefix("runtime=")
            {
                // runtime/org.freedesktop.Platform/x86_64/26.08
                runtime_branch = runtime.rsplit('/').next().map(str::to_owned);
            } else if section == "Context"
                && let Some(value) = line.strip_prefix("filesystems=")
            {
                filesystems.extend(
                    value
                        .split(';')
                        .filter(|entry| !entry.is_empty() && !entry.starts_with('!'))
                        .map(|entry| entry.split(':').next().unwrap_or(entry).to_owned()),
                );
            }
        }
        Sandbox {
            filesystems,
            talks_to,
            runtime_branch,
        }
    }

    /// Whether the user let Cubby run programs outside the sandbox (the
    /// `org.freedesktop.Flatpak` grant, through `flatpak-spawn --host`).
    /// Cubby never asks for it; Flatpak games need it (decision 0022).
    pub fn runs_on_host(&self) -> bool {
        self.talks_to.iter().any(|name| name == HOST_NAME)
    }

    /// Whether `path` lies in a folder the sandbox was granted, by
    /// `filesystems=` (home-relative entries against `home`).
    pub fn reaches(&self, path: &Path, home: &Path) -> bool {
        self.filesystems.iter().any(|granted| {
            let granted: PathBuf = match granted.as_str() {
                "host" | "host-os" | "home" => return true,
                other => match other.strip_prefix("~/") {
                    Some(rest) => home.join(rest),
                    None => PathBuf::from(other),
                },
            };
            granted.is_absolute() && path.starts_with(&granted)
        })
    }
}

/// The folder every instance of the app shares at run time:
/// `$XDG_RUNTIME_DIR/app/<app ID>`. Each `flatpak run` is a sandbox of its
/// own with its own `$XDG_RUNTIME_DIR`; only this folder is common to them
/// all (and to the host).
pub fn shared_runtime_dir(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("app").join(APP_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn granted_folders_are_read_from_the_context() {
        let info = "[Application]\nname=io.github.Mars7x.Cubby\n\
                    runtime=runtime/org.freedesktop.Platform/x86_64/26.08\n\n[Context]\n\
                    shared=network;ipc;\nfilesystems=/run/media;~/Games/Cubby:create;\
                    xdg-config/MangoHud:ro;!home;\n\n[Session Bus Policy]\n\
                    org.freedesktop.ScreenSaver=talk\norg.freedesktop.Flatpak=talk\n\n\
                    [Instance]\nfilesystems=/nope;\n";
        let sandbox = Sandbox::from_info(info);
        assert_eq!(sandbox.runtime_branch.as_deref(), Some("26.08"));
        assert_eq!(
            sandbox.filesystems,
            ["/run/media", "~/Games/Cubby", "xdg-config/MangoHud"]
        );
        let home = Path::new("/home/a");
        assert!(sandbox.reaches(Path::new("/run/media/a/games/Hike"), home));
        assert!(sandbox.reaches(Path::new("/home/a/Games/Cubby/Hike"), home));
        assert!(!sandbox.reaches(Path::new("/home/a/Games/Other"), home));
        assert!(sandbox.runs_on_host());
    }
}
