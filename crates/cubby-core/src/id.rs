use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Where a game in the library comes from.
///
/// New stores are added here. Adding a variant is a protocol change (see
/// `cubby-proto`'s version), which is deliberate: every frontend must decide
/// how to show a new source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Source {
    /// The Epic Games Store.
    Epic,
    /// A game the user added by pointing Cubby at an executable.
    Imported,
    /// Steam.
    Steam,
}

impl Source {
    /// The stable lowercase name used in [`GameId`]'s text form and on disk.
    pub const fn key(self) -> &'static str {
        match self {
            Source::Epic => "epic",
            Source::Imported => "imported",
            Source::Steam => "steam",
        }
    }

    /// The folder its games install into, inside the install folder:
    /// `~/Games/Epic Games/Sludge Life`.
    pub const fn folder(self) -> &'static str {
        match self {
            Source::Epic => "Epic Games",
            Source::Imported => "Imported",
            Source::Steam => "Steam",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "epic" => Some(Source::Epic),
            "imported" => Some(Source::Imported),
            "steam" => Some(Source::Steam),
            _ => None,
        }
    }
}

/// Identifies one game across restarts, processes and stores.
///
/// It pairs the [`Source`] with that source's own identifier: Epic's app name
/// for Epic games, a generated identifier for imported ones. Its text form is
/// `source:key`, for example `epic:Fortnite`, and round-trips through
/// [`fmt::Display`] and [`FromStr`]. It is serialised as that text, so a
/// deserialised identifier has passed the same checks as [`GameId::new`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct GameId {
    source: Source,
    key: String,
}

impl TryFrom<String> for GameId {
    type Error = InvalidGameId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<GameId> for String {
    fn from(id: GameId) -> Self {
        id.to_string()
    }
}

impl GameId {
    /// A game identifier, or an error if `key` is empty or contains a control
    /// character (the key ends up in paths, logs and the protocol).
    pub fn new(source: Source, key: impl Into<String>) -> Result<Self, InvalidGameId> {
        let key = key.into();
        if key.is_empty() || key.chars().any(char::is_control) {
            return Err(InvalidGameId(format!("{}:{key}", source.key())));
        }
        Ok(Self { source, key })
    }

    /// The store the game belongs to.
    pub fn source(&self) -> Source {
        self.source
    }

    /// The store's own identifier for the game.
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl fmt::Display for GameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.source.key(), self.key)
    }
}

impl FromStr for GameId {
    type Err = InvalidGameId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidGameId(text.to_owned());
        let (source, key) = text.split_once(':').ok_or_else(invalid)?;
        let source = Source::from_key(source).ok_or_else(invalid)?;
        GameId::new(source, key).map_err(|_| invalid())
    }
}

/// Text that isn't a valid [`GameId`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidGameId(String);

impl fmt::Display for InvalidGameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a game identifier: {:?}", self.0)
    }
}

impl std::error::Error for InvalidGameId {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_form_round_trips() {
        let id = GameId::new(Source::Epic, "Saltwind").unwrap();
        assert_eq!(id.to_string(), "epic:Saltwind");
        assert_eq!("epic:Saltwind".parse::<GameId>().unwrap(), id);
    }

    #[test]
    fn key_may_contain_colons() {
        let id: GameId = "imported:a:b".parse().unwrap();
        assert_eq!(id.key(), "a:b");
    }

    #[test]
    fn rejects_malformed_text() {
        for text in ["", "epic", "epic:", "gog:123", "epic:a\nb"] {
            assert!(text.parse::<GameId>().is_err(), "{text:?} parsed");
        }
    }
}
