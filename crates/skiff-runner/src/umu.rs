//! umu-launcher: finding the one built into Skiff's Flatpak, and looking a
//! game up in umu's fix database.

use serde::Deserialize;
use std::path::PathBuf;
use std::time::Duration;

const DATABASE: &str = "https://umu.openwinecomponents.org/umu_api.php";

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent(concat!("skiff/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// umu-run, as built into Skiff's Flatpak: the one on `path` (`/app/bin`).
pub fn find(path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    path.into_iter()
        .flat_map(std::env::split_paths)
        .map(|folder| folder.join("umu-run"))
        .find(|candidate| candidate.is_file())
}

#[derive(Deserialize)]
struct Entry {
    umu_id: Option<String>,
}

/// The game's umu identifier, which picks its fixes: looked up by store
/// (`egs`) and the store's name for it. `None` if umu has none, or the
/// database couldn't be reached (the game then runs without fixes).
pub fn lookup(store: &str, codename: &str) -> Option<String> {
    let url = format!(
        "{DATABASE}?store={}&codename={}",
        encode(store),
        encode(codename)
    );
    let mut reply = agent().get(url).call().ok()?;
    let body = reply
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .ok()?;
    parse_lookup(&body)
}

fn parse_lookup(body: &str) -> Option<String> {
    let entries: Vec<Entry> = serde_json::from_str(body).ok()?;
    entries
        .into_iter()
        .find_map(|entry| entry.umu_id.filter(|id| !id.is_empty()))
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_database_answer_gives_the_umu_id() {
        let found = r#"[{"title":"Grand Theft Auto V","umu_id":"umu-271590","acronym":"gtav","codename":"9d2d0eb64d5c44529cece33fe2a46482","store":"egs","exe_string":null,"notes":null}]"#;
        assert_eq!(parse_lookup(found).as_deref(), Some("umu-271590"));
        assert_eq!(parse_lookup("[]"), None);
        assert_eq!(parse_lookup("<html>"), None);
    }

    #[test]
    fn umu_is_found_on_the_path() {
        let folder = tempfile::tempdir().unwrap();
        let bin = folder.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("umu-run"), b"").unwrap();
        let path = std::ffi::OsString::from(bin.as_os_str());
        assert_eq!(find(Some(&path)), Some(bin.join("umu-run")));
        assert_eq!(find(None), None);
    }
}
