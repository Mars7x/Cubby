//! Services' sign-ins in the system keyring (the Secret Service: GNOME
//! Keyring, KWallet; the secret portal in a sandbox), encrypted at rest and
//! unlocked with the user's login, rather than in a file any program
//! running as the user could read. One item per service, found by its
//! `account` attribute.
//!
//! `oo7` is async; these calls block on it, and run on the service's
//! blocking threads like every other request.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;

/// A service's item: how it's found again (`account`: "epic"), and the
/// name the keyring shows for it (Passwords and Keys, KWallet).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Item {
    pub(crate) account: &'static str,
    pub(crate) label: &'static str,
}

impl Item {
    fn attributes(self) -> HashMap<&'static str, &'static str> {
        HashMap::from([("application", "skiff"), ("account", self.account)])
    }
}

/// What the keyring keeps for `item`, if anything.
pub(crate) fn load<T: DeserializeOwned>(item: Item) -> Result<Option<T>, String> {
    futures_lite::future::block_on(async {
        let keyring = open().await?;
        let items = keyring
            .search_items(&item.attributes())
            .await
            .map_err(describe)?;
        let Some(found) = items.first() else {
            return Ok(None);
        };
        if found.is_locked().await.map_err(describe)? {
            found.unlock().await.map_err(describe)?;
        }
        let secret = found.secret().await.map_err(describe)?;
        serde_json::from_slice(&secret)
            .map(Some)
            .map_err(|err| format!("the keyring's {} is damaged: {err}", item.label))
    })
}

/// Keeps `value` in the keyring as `item`, replacing any before it.
pub(crate) fn save<T: Serialize>(item: Item, value: &T) -> Result<(), String> {
    // Wiped from memory once handed over.
    let secret = zeroize::Zeroizing::new(serde_json::to_vec(value).map_err(|err| err.to_string())?);
    futures_lite::future::block_on(async {
        let keyring = open().await?;
        keyring
            .create_item(item.label, &item.attributes(), secret, true)
            .await
            .map_err(describe)
    })
}

/// Removes `item` from the keyring.
pub(crate) fn delete(item: Item) -> Result<(), String> {
    futures_lite::future::block_on(async {
        let keyring = open().await?;
        keyring.delete(&item.attributes()).await.map_err(describe)
    })
}

/// The default keyring, unlocked (the keyring may ask the user).
async fn open() -> Result<oo7::Keyring, String> {
    let keyring = oo7::Keyring::new().await.map_err(describe)?;
    if keyring.is_locked().await.map_err(describe)? {
        keyring.unlock().await.map_err(describe)?;
    }
    Ok(keyring)
}

fn describe(err: oo7::Error) -> String {
    format!("the system keyring couldn't be used: {err}")
}
