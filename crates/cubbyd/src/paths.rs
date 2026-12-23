//! Where the service keeps things, by the XDG base directory specification:
//! each kind of file in its own standard folder. In Cubby's Flatpak these
//! are the app's own, under `~/.var/app/io.github.Mars7x.Cubby/` (decision
//! 0024).

use std::path::{Path, PathBuf};

/// The folders the service uses, and where its socket goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// Where the socket goes ([`cubby_proto::socket_path_in`]).
    pub socket: PathBuf,
    /// Its folders.
    pub folders: Folders,
}

/// The service's folders, each `cubby` in its XDG base directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders {
    /// What the user chose (`$XDG_CONFIG_HOME/cubby`): preferences.
    pub config: PathBuf,
    /// What can't be had again (`$XDG_DATA_HOME/cubby`): the library,
    /// accounts, cloud-save records and backups, install records, Wine
    /// prefixes, Workshop items, and games installed by default.
    pub data: PathBuf,
    /// What's kept between runs but isn't worth keeping elsewhere
    /// (`$XDG_STATE_HOME/cubby`): logs, the download queue.
    pub state: PathBuf,
    /// What can be downloaded or made again (`$XDG_CACHE_HOME/cubby`):
    /// pictures, shader caches, Steam's shared installers, lists looked up.
    pub cache: PathBuf,
}

impl Folders {
    /// All four under `root` (`root/data`, `root/config`…), for tests.
    pub fn under(root: &Path) -> Folders {
        Folders {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            cache: root.join("cache"),
        }
    }

    /// Where games install unless the user chose elsewhere.
    pub(crate) fn games(&self) -> PathBuf {
        self.data.join("games")
    }

    /// The data folder every XDG app shares (`$XDG_DATA_HOME`), where umu
    /// and Steam keep their own folders.
    pub(crate) fn shared_data(&self) -> Option<&Path> {
        self.data.parent()
    }
}

impl Paths {
    /// The paths for this session, or a message saying which variable is
    /// missing.
    pub fn from_env() -> Result<Paths, String> {
        Paths::from_vars(|name| std::env::var_os(name))
    }

    fn from_vars(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Result<Paths, String> {
        let absolute = |name: &str| {
            var(name)
                .filter(|value| Path::new(value).is_absolute())
                .map(PathBuf::from)
        };
        let socket = cubby_proto::socket_path_in(absolute("XDG_RUNTIME_DIR").as_deref())
            .ok_or("XDG_RUNTIME_DIR is not set to an absolute path")?;
        let home = absolute("HOME");
        let base = |variable: &str, default: &str| {
            absolute(variable)
                .or_else(|| home.as_ref().map(|home| home.join(default)))
                .map(|base| base.join("cubby"))
                .ok_or_else(|| format!("neither {variable} nor HOME is set to an absolute path"))
        };
        Ok(Paths {
            socket,
            folders: Folders {
                config: base("XDG_CONFIG_HOME", ".config")?,
                data: base("XDG_DATA_HOME", ".local/share")?,
                state: base("XDG_STATE_HOME", ".local/state")?,
                cache: base("XDG_CACHE_HOME", ".cache")?,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn vars<'a>(pairs: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsStr::new(value).to_owned())
        }
    }

    #[test]
    fn follows_xdg_variables() {
        let paths = Paths::from_vars(vars(&[
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ("XDG_DATA_HOME", "/app/data"),
            ("XDG_CONFIG_HOME", "/app/config"),
            ("XDG_STATE_HOME", "/app/state"),
            ("XDG_CACHE_HOME", "/app/cache"),
            ("HOME", "/home/me"),
        ]))
        .unwrap();
        assert_eq!(
            paths.socket,
            Path::new("/run/user/1000/app/io.github.Mars7x.Cubby/cubbyd.sock")
        );
        assert_eq!(paths.folders.data, Path::new("/app/data/cubby"));
        assert_eq!(paths.folders.config, Path::new("/app/config/cubby"));
        assert_eq!(paths.folders.state, Path::new("/app/state/cubby"));
        assert_eq!(paths.folders.cache, Path::new("/app/cache/cubby"));
        assert_eq!(paths.folders.games(), Path::new("/app/data/cubby/games"));
    }

    #[test]
    fn falls_back_to_home() {
        let paths = Paths::from_vars(vars(&[
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ("XDG_DATA_HOME", "relative"),
            ("HOME", "/home/me"),
        ]))
        .unwrap();
        assert_eq!(paths.folders.data, Path::new("/home/me/.local/share/cubby"));
        assert_eq!(paths.folders.config, Path::new("/home/me/.config/cubby"));
        assert_eq!(
            paths.folders.state,
            Path::new("/home/me/.local/state/cubby")
        );
        assert_eq!(paths.folders.cache, Path::new("/home/me/.cache/cubby"));
    }

    #[test]
    fn needs_a_runtime_folder() {
        assert!(Paths::from_vars(vars(&[("HOME", "/home/me")])).is_err());
    }
}
