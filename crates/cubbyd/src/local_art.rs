//! Pictures for the user's own games (imported programs and Flatpaks), which
//! come with none: the Steam store's for the game of the same name, found
//! through its public search with no account. Only a name that matches is
//! taken; a game the store doesn't sell keeps its plain tile. They're looked
//! for when a game is added, and once each start for any still without a
//! cover (its picture may have been cleared from the cache, or the store
//! unreachable last time).

use crate::Service;
use cubby_core::{GameId, Source};
use std::sync::Arc;

/// Looks for pictures for each imported game without a cover, one after
/// another on a thread of its own.
pub fn start(service: Arc<Service>) {
    let weak = Arc::downgrade(&service);
    drop(service);
    let started = std::thread::Builder::new()
        .name("local art".into())
        .spawn(move || {
            let Some(service) = weak.upgrade() else {
                return;
            };
            for game in service.without_covers() {
                service.find_local_art(&game);
            }
        });
    if let Err(err) = started {
        eprintln!("cubbyd: couldn't start looking for pictures: {err}");
    }
}

impl Service {
    /// The imported games with no cover, or one no longer on disk.
    fn without_covers(&self) -> Vec<GameId> {
        self.library()
            .entries()
            .filter(|entry| entry.game.id.source() == Source::Imported)
            .filter(|entry| {
                entry
                    .game
                    .art
                    .cover
                    .as_ref()
                    .is_none_or(|cover| !cover.exists())
            })
            .map(|entry| entry.game.id.clone())
            .collect()
    }

    /// Looks for `game`'s pictures in the background ([`Service::find_local_art`]).
    pub(crate) fn find_local_art_soon(&self, game: GameId) {
        let weak = self.this();
        let _ = std::thread::Builder::new()
            .name("local art".into())
            .spawn(move || {
                if let Some(service) = weak.upgrade() {
                    service.find_local_art(&game);
                }
            });
    }

    /// Finds an imported `game`'s cover and key art by its title, keeps
    /// them in the cache, and tells clients. Its own pictures (a Flatpak's
    /// icon) stay.
    #[cfg(feature = "steam")]
    pub(crate) fn find_local_art(&self, game: &GameId) {
        let Some(title) = self
            .library()
            .get(game)
            .map(|entry| entry.game.title.clone())
        else {
            return;
        };
        let Some(folder) = self
            .cache()
            .map(|cache| cache.join("art").join("local").join(game.key()))
        else {
            return;
        };
        let appid = match cubby_steam::library::find_app(&title) {
            Ok(Some(appid)) => appid,
            Ok(None) => return,
            Err(err) => {
                eprintln!("cubbyd: couldn't look for {title}'s pictures: {err}");
                return;
            }
        };
        let (covers, heroes) = cubby_steam::library::unhashed_pictures(appid);
        let fetch = |urls: &[String], name: &str| {
            urls.iter().find_map(|url| {
                let bytes = cubby_steam::library::picture(url).ok()?;
                let kind = crate::util::kind(&bytes)
                    .map_or_else(|| crate::util::extension(url), str::to_owned);
                let path = folder.join(format!("{name}.{kind}"));
                crate::disk::write_atomically(&path, &bytes).ok()?;
                Some(path)
            })
        };
        let (cover, hero) = (fetch(&covers, "cover"), fetch(&heroes, "hero"));
        if cover.is_none() && hero.is_none() {
            return;
        }
        let changed = self.edit_library(|entries| {
            let entry = entries.get_mut(game)?;
            let art = &mut entry.game.art;
            art.cover = cover.or(art.cover.take());
            art.hero = hero.or(art.hero.take());
            Some(entry.game.clone())
        });
        if let Ok(Some(changed)) = changed {
            self.publish(cubby_proto::Event::GameChanged(Box::new(changed)));
        }
    }

    /// Without Steam's code there's nowhere to look.
    #[cfg(not(feature = "steam"))]
    pub(crate) fn find_local_art(&self, _game: &GameId) {}
}
