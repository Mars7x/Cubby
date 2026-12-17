//! The protocol between `skiffd` and its clients (the app and the CLI).
//!
//! A client connects to the daemon's Unix socket ([`socket_path`]), sends
//! [`Request::Hello`] first, and then any requests it likes. Each request
//! carries a [`RequestId`] the daemon echoes in its reply, so replies can come
//! back in any order. After [`Request::Subscribe`] the daemon also pushes
//! [`Event`]s as things change.
//!
//! This crate is sans-I/O: it defines the messages and turns them into bytes
//! and back ([`encode`], [`FrameDecoder`]), but never touches a socket or an
//! async runtime. The daemon drives it from tokio and the Skaera app from its
//! own executor, and tests drive it from plain byte buffers.
//! `docs/decisions/0004-daemon-and-ipc.md` explains the design.

mod frame;
mod message;
mod service;
mod socket;

pub use frame::{DecodeError, FrameDecoder, MAX_FRAME_LEN, encode};
pub use message::{
    Account, AccountState, Achievement, Achievements, AntiCheat, AntiCheatLinux, AppGridLauncher,
    BackupReason, BanRisk, Branch, Branches, Chat, ChatMessage, ClientAccount, ClientMessage,
    Compared, ComparedAchievement, Compatibility, Conversation, Drive, Error, ErrorKind, Event,
    Flatpak, Friend, FriendGame, FriendProfile, Friends, InstallOptions, Keeper, LocalSaves,
    NewsBlock, NewsPost, OptionalPart, OwnStatus, Presence, Request, RequestId, Response,
    RunnerPart, RunnerSetup, Runners, SaveBackup, SaveNotice, SaveState, SaveStatus, ServerMessage,
    SetupStep, Shown, SignInStep, SignInWith, StartProgress, StartStep, Status, Wished, Workshop,
    WorkshopItem, WorkshopState,
};
pub use service::{
    Features, Person, ServiceInfo, Shop, ShopAction, ShopCookie, ShopSignIn, SignInWay,
};
pub use socket::{socket_path, socket_path_in};

/// The protocol version a client and daemon must share.
///
/// The encoding is compact and not self-describing: adding, removing or
/// reordering a field or variant anywhere in the messages (including the
/// `skiff-core` types they carry) changes it. Any such change bumps this
/// number. The app and daemon ship together, so a mismatch means an old daemon
/// is still running; the app stops it and starts the new one
/// (`docs/decisions/0004-daemon-and-ipc.md`).
pub const PROTOCOL_VERSION: u32 = 68;

/// A service's refusal of a window speaking another protocol: the one
/// message every Skiff must read alike, whatever its version, so it's
/// words, not fields (frames have no field names, so an older or newer
/// `Error` couldn't be read). Made and read only here, so the wording can't
/// drift: "skiff 0.1.0 speaks protocol 64; it makes way for yours, and
/// this skiffd speaks 63". Every skiffd so far has worded it this way.
pub fn version_refusal(client: &str, protocol: u32, makes_way: bool) -> String {
    let making_way = if makes_way {
        "it makes way for yours, and "
    } else {
        ""
    };
    format!(
        "{client} speaks protocol {protocol}; {making_way}this skiffd speaks {PROTOCOL_VERSION}"
    )
}

/// What a [`version_refusal`] says: the protocol the service speaks, and
/// whether it makes way for the window's newer service.
pub fn read_version_refusal(message: &str) -> Option<(u32, bool)> {
    let (_, after) = message.rsplit_once("this skiffd speaks ")?;
    let protocol = after
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    Some((protocol, message.contains("makes way")))
}

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn a_version_refusal_reads_back_as_it_was_made() {
        let refusal = version_refusal("skiff 0.1.0", PROTOCOL_VERSION + 1, true);
        assert_eq!(
            read_version_refusal(&refusal),
            Some((PROTOCOL_VERSION, true))
        );
        let refusal = version_refusal("skiff 0.1.0", PROTOCOL_VERSION + 1, false);
        assert_eq!(
            read_version_refusal(&refusal),
            Some((PROTOCOL_VERSION, false))
        );
        // As older services worded it.
        assert_eq!(
            read_version_refusal("skiff 0.1.0 speaks protocol 5, and this skiffd speaks 4"),
            Some((4, false))
        );
        assert_eq!(read_version_refusal("no version here"), None);
    }
}
