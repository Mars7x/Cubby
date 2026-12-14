use std::path::{Path, PathBuf};

/// The socket's file name inside its folder.
const SOCKET_NAME: &str = "skiffd.sock";

/// Where the daemon listens: the folder all of the Flatpak's sandboxes
/// share (`$XDG_RUNTIME_DIR/app/<app ID>/skiffd.sock`, decision 0022).
///
/// `None` when `XDG_RUNTIME_DIR` is unset or not absolute. Skiff doesn't fall
/// back to a shared folder like `/tmp`, where another user could create the
/// socket first.
pub fn socket_path() -> Option<PathBuf> {
    socket_path_in(
        std::env::var_os("XDG_RUNTIME_DIR")
            .as_deref()
            .map(Path::new),
    )
}

/// [`socket_path`] for a given runtime folder, for tests and callers that
/// already know it.
pub fn socket_path_in(runtime_dir: Option<&Path>) -> Option<PathBuf> {
    let runtime_dir = runtime_dir.filter(|dir| dir.is_absolute())?;
    Some(skiff_core::sandbox::shared_runtime_dir(runtime_dir).join(SOCKET_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lives_under_the_runtime_folder() {
        assert_eq!(
            socket_path_in(Some(Path::new("/run/user/1000"))),
            Some(PathBuf::from(
                "/run/user/1000/app/io.github.Mars7x.Skiff/skiffd.sock"
            ))
        );
    }

    #[test]
    fn refuses_missing_or_relative_folders() {
        assert_eq!(socket_path_in(None), None);
        assert_eq!(socket_path_in(Some(Path::new("run"))), None);
    }
}
