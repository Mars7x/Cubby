//! Answers the window has at once: the last one known (kept on disk
//! between runs, where it's nothing private) while a fresh one is asked for
//! in the background and told as an event if it differs. For what asks a
//! store every time, such as a game's achievements or a friend's profile,
//! so a page shows them as it opens rather than after the network.

use crate::Service;
use cubby_proto::{Error, Event};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Mutex;

/// Whether a store's pictures may be fetched while answering: not while
/// the window waits, only in the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pictures {
    /// Fetched if missing.
    Fetch,
    /// Only those already on disk.
    OnDisk,
}

/// An answer that can be kept.
pub(crate) trait Answer:
    Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static
{
    /// Whether this fresh answer lacks something `kept` had (the account's
    /// progress, unreachable a moment): then `kept` stays.
    fn lacks(&self, _kept: &Self) -> bool {
        false
    }

    /// What's kept of it: all of it, unless some of it goes stale unseen
    /// (a conversation's unread count, once read in another window).
    fn to_keep(&self) -> Self {
        self.clone()
    }
}

/// One kind of answer, by key, as last known.
#[derive(Debug)]
pub(crate) struct Kept<K, V> {
    /// Its file in the cache folder; `None` for what's kept only while the
    /// service runs (people's messages, which aren't written to disk).
    file: Option<&'static str>,
    /// What's known, read from the file the first time it's needed.
    known: Mutex<Option<HashMap<K, V>>>,
    /// Keys being asked afresh, so one is asked once at a time.
    checking: Mutex<HashSet<K>>,
}

impl<K, V> Kept<K, V>
where
    K: Clone + Eq + Hash + Serialize + DeserializeOwned + Send + 'static,
    V: Answer,
{
    /// Kept in `file` in the cache folder, between runs.
    pub(crate) fn on_disk(file: &'static str) -> Self {
        Kept {
            file: Some(file),
            known: Mutex::new(None),
            checking: Mutex::default(),
        }
    }

    /// Kept only while the service runs.
    pub(crate) fn in_memory() -> Self {
        Kept {
            file: None,
            known: Mutex::new(None),
            checking: Mutex::default(),
        }
    }

    fn path(&self, service: &Service) -> Option<std::path::PathBuf> {
        Some(service.cache()?.join(self.file?))
    }

    fn get(&self, service: &Service, key: &K) -> Option<V> {
        let mut known = crate::util::lock(&self.known);
        self.loaded(service, &mut known).get(key).cloned()
    }

    fn put(&self, service: &Service, key: K, value: V) {
        let mut known = crate::util::lock(&self.known);
        self.loaded(service, &mut known)
            .insert(key, value.to_keep());
        // Written as pairs: JSON keys are strings, these keys aren't.
        let Some(path) = self.path(service) else {
            return;
        };
        let pairs: Vec<(&K, &V)> = known.iter().flatten().collect();
        if let Ok(json) = serde_json::to_vec(&pairs) {
            let _ = crate::disk::write_atomically(&path, &json);
        }
    }

    /// Changes `key`'s kept answer, if there is one, as what happened
    /// meanwhile says (a message that came, a chat left).
    pub(crate) fn update(&self, service: &Service, key: &K, change: impl FnOnce(&mut V)) {
        let Some(mut value) = self.get(service, key) else {
            return;
        };
        change(&mut value);
        self.put(service, key.clone(), value);
    }

    fn loaded<'a>(
        &self,
        service: &Service,
        known: &'a mut Option<HashMap<K, V>>,
    ) -> &'a mut HashMap<K, V> {
        known.get_or_insert_with(|| {
            self.path(service)
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|json| serde_json::from_slice::<Vec<(K, V)>>(&json).ok())
                .map(|pairs| pairs.into_iter().collect())
                .unwrap_or_default()
        })
    }

    /// Takes `key`'s turn to be asked afresh; `false` if it's being asked.
    fn start_checking(&self, key: &K) -> bool {
        crate::util::lock(&self.checking).insert(key.clone())
    }

    fn done_checking(&self, key: &K) {
        crate::util::lock(&self.checking).remove(key);
    }
}

/// How one kind of answer is asked for and told.
pub(crate) struct Asking<K: 'static, V: 'static> {
    /// Where it's kept, in the service.
    pub(crate) kept: fn(&Service) -> &Kept<K, V>,
    /// Asks the store.
    pub(crate) ask: fn(&Service, &K, Pictures) -> Result<V, Error>,
    /// The event telling a fresh answer.
    pub(crate) changed: fn(K, V) -> Event,
}

impl Service {
    /// `key`'s answer: the one last known, at once, else asked now without
    /// fetching pictures. Either way it's asked afresh in the background,
    /// pictures and all, and told if it changed.
    pub(crate) fn kept_answer<K, V>(
        &self,
        asking: &'static Asking<K, V>,
        key: K,
    ) -> Result<V, Error>
    where
        K: Clone + Eq + Hash + Serialize + DeserializeOwned + Send + 'static,
        V: Answer,
    {
        let kept = (asking.kept)(self);
        let answer = match kept.get(self, &key) {
            Some(known) => known,
            None => {
                let fresh = (asking.ask)(self, &key, Pictures::OnDisk)?;
                kept.put(self, key.clone(), fresh.clone());
                fresh
            }
        };
        self.refresh_kept(asking, key, answer.clone());
        Ok(answer)
    }

    /// Asks for `key`'s answer afresh in the background, once at a time,
    /// keeping and telling it if it isn't `shown`.
    fn refresh_kept<K, V>(&self, asking: &'static Asking<K, V>, key: K, shown: V)
    where
        K: Clone + Eq + Hash + Serialize + DeserializeOwned + Send + 'static,
        V: Answer,
    {
        if !(asking.kept)(self).start_checking(&key) {
            return;
        }
        let Some(service) = self.this().upgrade() else {
            (asking.kept)(self).done_checking(&key);
            return;
        };
        let checked = key.clone();
        let spawned = std::thread::Builder::new()
            .name("kept-answer".into())
            .spawn(move || {
                match (asking.ask)(&service, &key, Pictures::Fetch) {
                    Ok(fresh) if fresh != shown && !fresh.lacks(&shown) => {
                        (asking.kept)(&service).put(&service, key.clone(), fresh.clone());
                        service.publish((asking.changed)(key.clone(), fresh));
                    }
                    Ok(_) => {}
                    // What was kept stays shown; the next look asks again.
                    Err(err) => eprintln!("cubbyd: couldn't look afresh: {err}"),
                }
                (asking.kept)(&service).done_checking(&key);
            });
        if spawned.is_err() {
            (asking.kept)(self).done_checking(&checked);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubby_core::GameId;
    use cubby_proto::{Achievement, Achievements, ErrorKind};
    use std::time::{Duration, Instant};

    /// What the store answers in this test: `None` while it can't be
    /// reached; how it was asked; and, if set, what it answers when asked
    /// afresh in the background (with pictures). Set up front: the
    /// background ask may come before the first answer is even returned.
    static STORE: Mutex<(Answer, Vec<Pictures>, Option<Option<Achievements>>)> =
        Mutex::new((None, Vec::new(), None));

    /// The store's answer: `None` while it can't be reached.
    type Answer = Option<Option<Achievements>>;

    static ASKING: Asking<GameId, Option<Achievements>> = Asking {
        kept: |service| &service.achievements,
        ask: |_, _, pictures| {
            let mut store = crate::util::lock(&STORE);
            store.1.push(pictures);
            let answer = match (pictures, &store.2) {
                (Pictures::Fetch, Some(fresh)) => Some(fresh.clone()),
                _ => store.0.clone(),
            };
            answer.ok_or_else(|| Error::new(ErrorKind::Store, "unreachable"))
        },
        changed: |game, achievements| Event::AchievementsChanged { game, achievements },
    };

    fn unlocked(count: usize) -> Option<Achievements> {
        Some(Achievements {
            list: (0..count)
                .map(|n| Achievement {
                    id: n.to_string(),
                    title: format!("Achievement {n}"),
                    description: String::new(),
                    hidden: false,
                    xp: 0,
                    rarity: None,
                    unlocked: None,
                    icon: None,
                })
                .collect(),
            progress_known: true,
        })
    }

    #[test]
    fn the_last_answer_comes_at_once_and_a_fresh_one_follows() {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            Service::new(
                crate::Library::in_memory(),
                crate::Jobs::in_memory(),
                crate::StoredPreferences::in_memory(),
            )
            .with_folders(crate::Folders::under(dir.path()))
            .shared()
        };
        let game: GameId = "steam:620".parse().unwrap();
        let service = open();
        let mut events = service.subscribe();

        // Asked the first time, without waiting on pictures; then asked
        // afresh in the background, with them, and told.
        *crate::util::lock(&STORE) = (Some(unlocked(1)), Vec::new(), Some(unlocked(2)));
        assert_eq!(
            service.kept_answer(&ASKING, game.clone()).unwrap(),
            unlocked(1)
        );
        let until = Instant::now() + Duration::from_secs(5);
        let fresh = loop {
            match events.try_recv() {
                Ok(Event::AchievementsChanged { achievements, .. }) => break achievements,
                Ok(_) => {}
                Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
                Err(err) => panic!("no fresh answer: {err}"),
            }
        };
        assert_eq!(fresh, unlocked(2));
        assert_eq!(
            &crate::util::lock(&STORE).1[..2],
            [Pictures::OnDisk, Pictures::Fetch]
        );

        // After a restart, with the store unreachable, the kept answer
        // still comes at once.
        drop(service);
        *crate::util::lock(&STORE) = (None, Vec::new(), None);
        assert_eq!(open().kept_answer(&ASKING, game).unwrap(), unlocked(2));
    }

    #[test]
    fn messages_stay_off_disk_and_follow_those_that_come() {
        use cubby_core::{Source, UnixTime};
        use cubby_proto::{Chat, ChatMessage, Conversation, Person};
        let dir = tempfile::tempdir().unwrap();
        let service = Service::new(
            crate::Library::in_memory(),
            crate::Jobs::in_memory(),
            crate::StoredPreferences::in_memory(),
        )
        .with_folders(crate::Folders::under(dir.path()))
        .shared();
        let chat = Chat::Friend(Person {
            source: Source::Steam,
            id: "1".into(),
        });
        let said = |text: &str, at: u64| ChatMessage {
            mine: false,
            from: None,
            text: text.into(),
            at: UnixTime(at),
        };
        service
            .messages
            .put(&service, chat.clone(), vec![said("hello", 10)]);
        service.conversations.put(
            &service,
            Source::Steam,
            vec![Conversation {
                chat: chat.clone(),
                name: "Friend".into(),
                last: Some(said("hello", 10)),
                at: UnixTime(10),
                unread: 3,
                members_on: None,
                members: Vec::new(),
            }],
        );

        service.publish(Event::Message {
            chat: chat.clone(),
            message: said("still there?", 20),
        });
        let messages = service.messages.get(&service, &chat).unwrap();
        assert_eq!(messages, [said("hello", 10), said("still there?", 20)]);
        let conversations = service.conversations.get(&service, &Source::Steam).unwrap();
        assert_eq!(conversations[0].last, Some(said("still there?", 20)));
        assert_eq!(conversations[0].at, UnixTime(20));
        // A kept unread count could be stale; the fresh look brings it.
        assert_eq!(conversations[0].unread, 0);

        // Nothing of them is written to disk.
        let written: Vec<_> = walk(dir.path());
        assert!(
            written.iter().all(|file| {
                let text = std::fs::read_to_string(file).unwrap_or_default();
                !text.contains("still there?")
            }),
            "{written:?}"
        );
    }

    fn walk(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files.extend(walk(&path));
            } else {
                files.push(path);
            }
        }
        files
    }
}
