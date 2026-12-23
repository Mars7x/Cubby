//! What the window remembers between launches, in a small `key=value` file
//! in Cubby's state folder (`$XDG_STATE_HOME/cubby/window`): the library's
//! sort, and the sidebar's rows as last shown, so they're there from the
//! first frame rather than arriving with the service's answers. Everything
//! else is the daemon's, which keeps its own.

use super::navigation::Sort;
use cubby_core::{GameId, Source};
use std::path::PathBuf;

/// The file, if there's a state folder.
fn file() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from)?;
    state
        .is_absolute()
        .then(|| state.join("cubby").join("window"))
}

/// The sort last chosen, if one was.
pub(super) fn sort() -> Option<Sort> {
    // Tests start from Title, whatever the computer running them chose.
    if cfg!(test) {
        return None;
    }
    sort_in(&std::fs::read_to_string(file()?).ok()?)
}

/// Remembers `sort` for the next launch.
pub(super) fn keep_sort(sort: Sort) {
    keep(&[("sort", vec![sort.label().to_owned()])]);
}

/// The sort a file's text names.
fn sort_in(text: &str) -> Option<Sort> {
    let named = text
        .lines()
        .find_map(|line| line.strip_prefix("sort="))?
        .trim();
    Sort::ALL.into_iter().find(|sort| sort.label() == named)
}

/// The sidebar's rows that depend on the service, as last shown: each
/// service's library and shop, by source and name, the wishlists, and
/// whether Friends showed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SidebarRows {
    pub(crate) libraries: Vec<(Source, String)>,
    pub(crate) shops: Vec<(Source, String)>,
    pub(crate) wishlists: Vec<Source>,
    pub(crate) friends: bool,
}

/// The sidebar's rows as last shown, if they were kept.
pub(super) fn sidebar() -> Option<SidebarRows> {
    if cfg!(test) {
        return None;
    }
    let text = std::fs::read_to_string(file()?).ok()?;
    sidebar_in(&text)
}

/// Remembers the sidebar's rows for the next launch.
pub(super) fn keep_sidebar(rows: &SidebarRows) {
    let named = |list: &[(Source, String)]| {
        list.iter()
            .map(|(source, name)| format!("{}:{name}", source.key()))
            .collect::<Vec<_>>()
    };
    keep(&[
        ("library", named(&rows.libraries)),
        ("shop", named(&rows.shops)),
        (
            "wishlist",
            rows.wishlists
                .iter()
                .map(|source| source.key().to_owned())
                .collect(),
        ),
        ("friends", vec![u8::from(rows.friends).to_string()]),
        ("sidebar", vec!["kept".to_owned()]),
    ]);
}

/// Writes `entries` over those of the same keys, keeping the rest.
fn keep(entries: &[(&str, Vec<String>)]) {
    if cfg!(test) {
        return;
    }
    let Some(file) = file() else {
        return;
    };
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let mut lines: Vec<String> = text
        .lines()
        .filter(|line| {
            let key = line.split_once('=').map_or(*line, |(key, _)| key);
            !entries.iter().any(|(kept, _)| *kept == key)
        })
        .map(str::to_owned)
        .collect();
    for (key, values) in entries {
        lines.extend(values.iter().map(|value| format!("{key}={value}")));
    }
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    // Written aside, then moved into place, so a crash never leaves half.
    let aside = file.with_extension("new");
    if std::fs::write(&aside, lines.join("\n") + "\n").is_ok() {
        let _ = std::fs::rename(&aside, &file);
    }
}

/// The sidebar's rows a file's text names, if it has them.
fn sidebar_in(text: &str) -> Option<SidebarRows> {
    let values = |key: &'static str| {
        text.lines()
            .filter_map(move |line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    values("sidebar").next()?;
    let source = |key: &str| {
        format!("{key}:x")
            .parse::<GameId>()
            .ok()
            .map(|id| id.source())
    };
    let named = |line: &str| {
        let (key, name) = line.split_once(':')?;
        Some((source(key)?, name.to_owned()))
    };
    Some(SidebarRows {
        libraries: values("library").filter_map(named).collect(),
        shops: values("shop").filter_map(named).collect(),
        wishlists: values("wishlist").filter_map(source).collect(),
        friends: values("friends").any(|value| value == "1"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sort_reads_back_by_its_name() {
        assert_eq!(sort_in("sort=Most played\n"), Some(Sort::MostPlayed));
        assert_eq!(
            sort_in("library=epic:Epic\nsort=Size on disk"),
            Some(Sort::Size)
        );
        // Unknown or missing: none, so the library starts by title.
        assert_eq!(sort_in("sort=Somewhere"), None);
        assert_eq!(sort_in(""), None);
    }

    #[test]
    fn the_sidebar_reads_back_as_it_was_kept() {
        let text = "filter=Installed\nlibrary=epic:Epic Games\nlibrary=steam:Steam\nshop=epic:Epic Games Store\nwishlist=steam\nfriends=1\nsidebar=kept\n";
        assert_eq!(
            sidebar_in(text),
            Some(SidebarRows {
                libraries: vec![
                    (Source::Epic, "Epic Games".into()),
                    (Source::Steam, "Steam".into())
                ],
                shops: vec![(Source::Epic, "Epic Games Store".into())],
                wishlists: vec![Source::Steam],
                friends: true,
            })
        );
        // Never kept: none, so nothing is guessed.
        assert_eq!(sidebar_in("filter=Installed\n"), None);
    }
}
