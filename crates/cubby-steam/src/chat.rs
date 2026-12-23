//! Messages with friends, as Steam's own chat sends them (the
//! `FriendMessages` service; the session signs on in the new chat mode).
//!
//! - **History:** `FriendMessages.GetRecentMessages`, the newest of a
//!   conversation.
//! - **Sending:** `FriendMessages.SendMessage`, echoed to the account's
//!   other sessions, so the Steam client and phone show it too.
//! - **Arriving:** `FriendMessagesClient.IncomingMessage`, a message nobody
//!   waits for ([`read_event`]): a friend's, or the account's own sent from
//!   elsewhere (`local_echo`). Typing notices are left out.
//! - **Read:** `FriendMessages.AckMessage` marks a conversation read up to
//!   a time, so other clients stop showing it unread.
//!
//! - **Conversations:** `FriendMessages.GetActiveMessageSessions`, the
//!   friends talked with lately, with what's unread.
//! - **Group chats:** the account's chat room groups
//!   (`ChatRoom.GetMyChatRoomGroups`), each with its rooms; a room's history
//!   (`ChatRoom.GetMessageHistory`), sending (`ChatRoom.SendChatMessage`),
//!   arrivals (`ChatRoomClient.NotifyIncomingChatMessage`) and marking read
//!   (`ChatRoom.AckChatMessage`).
//!
//! Text is sent plain (no BBCode), and read without it.

use crate::Result;
use crate::cm::Packet;
use crate::proto::{self, emsg};
use crate::session::Session;

/// One message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The friend (SteamID64).
    pub friend: u64,
    /// Sent by the account.
    pub mine: bool,
    /// What it says.
    pub text: String,
    /// When the server had it, in Unix seconds.
    pub at: u32,
}

/// A message in a group chat's room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMessage {
    /// The group.
    pub group: u64,
    /// The room in it.
    pub room: u64,
    /// Who said it (SteamID64).
    pub sender: u64,
    /// What it says.
    pub text: String,
    /// When the server had it, in Unix seconds.
    pub at: u32,
}

/// A message that arrived ([`read_event`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// From (or to) a friend.
    Friend(Message),
    /// In a group chat.
    Group(GroupMessage),
}

/// A friend talked with lately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// The friend (SteamID64).
    pub friend: u64,
    /// When the last message was, in Unix seconds.
    pub last: u32,
    /// Messages from them not yet seen.
    pub unread: u32,
}

/// A group chat: the account's place in a chat room group, its default
/// room the one Cubby shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The group.
    pub group: u64,
    /// Its default room.
    pub room: u64,
    /// Its name.
    pub name: String,
    /// How many members are on now.
    pub members_on: u32,
    /// Some of its members (SteamID64), as Steam lists them.
    pub members: Vec<u64>,
    /// The room's last message: who (SteamID64), what, when.
    pub last: Option<(u64, String, u32)>,
    /// Whether the room has messages since the account last read it.
    pub unread: bool,
}

/// The SteamID64 of an individual account id.
pub fn steamid_of(account: u32) -> u64 {
    INDIVIDUAL + u64::from(account)
}

/// An individual account's SteamID64, less its account id.
const INDIVIDUAL: u64 = 76_561_197_960_265_728;

/// A chat entry that's a message (`EChatEntryType`), not typing.
const CHAT_MESSAGE: i32 = 1;

/// The account id inside a SteamID64.
fn account_of(steamid: u64) -> u32 {
    (steamid & 0xffff_ffff) as u32
}

/// The newest `count` messages with `friend`, oldest first.
pub fn recent(session: &Session, friend: u64, count: u32) -> Result<Vec<Message>> {
    let answer: proto::GetRecentMessagesResponse = session.connection.call(
        "FriendMessages.GetRecentMessages#1",
        &proto::GetRecentMessagesRequest {
            steamid1: Some(session.steamid),
            steamid2: Some(friend),
            count: Some(count),
            most_recent_conversation: Some(false),
            bbcode_format: Some(false),
        },
        true,
    )?;
    let own = account_of(session.steamid);
    let mut messages: Vec<(u32, u32, Message)> = answer
        .messages
        .into_iter()
        .map(|message| {
            let at = message.timestamp.unwrap_or(0);
            (
                at,
                message.ordinal.unwrap_or(0),
                Message {
                    friend,
                    mine: message.accountid == Some(own),
                    text: message.message.unwrap_or_default(),
                    at,
                },
            )
        })
        .collect();
    messages.sort_by_key(|(at, ordinal, _)| (*at, *ordinal));
    Ok(messages
        .into_iter()
        .map(|(_, _, message)| message)
        .collect())
}

/// Sends `text` to `friend`, as plain text: the message as Steam has it.
pub fn send(session: &Session, friend: u64, text: &str) -> Result<Message> {
    let answer: proto::SendFriendMessageResponse = session.connection.call(
        "FriendMessages.SendMessage#1",
        &proto::SendFriendMessageRequest {
            steamid: Some(friend),
            chat_entry_type: Some(CHAT_MESSAGE),
            message: Some(text.to_owned()),
            contains_bbcode: Some(false),
            echo_to_sender: Some(true),
        },
        true,
    )?;
    Ok(Message {
        friend,
        mine: true,
        text: answer
            .message_without_bb_code
            .or(answer.modified_message)
            .filter(|said| !said.is_empty())
            .unwrap_or_else(|| text.to_owned()),
        at: answer.server_timestamp.unwrap_or(0),
    })
}

/// Marks the conversation with `friend` read up to `at`.
pub fn mark_read(session: &Session, friend: u64, at: u32) -> Result<()> {
    session.connection.notify(
        "FriendMessages.AckMessage#1",
        &proto::AckFriendMessage {
            steamid_partner: Some(friend),
            timestamp: Some(at),
        },
    )
}

/// The friends talked with lately, most recent first.
pub fn conversations(session: &Session) -> Result<Vec<Conversation>> {
    let answer: proto::GetActiveMessageSessionsResponse = session.connection.call(
        "FriendMessages.GetActiveMessageSessions#1",
        &proto::GetActiveMessageSessionsRequest {
            lastmessage_since: Some(0),
            only_sessions_with_messages: Some(true),
        },
        true,
    )?;
    let mut found: Vec<Conversation> = answer
        .message_sessions
        .into_iter()
        .filter_map(|session| {
            Some(Conversation {
                friend: steamid_of(session.accountid_friend?),
                last: session.last_message.unwrap_or(0),
                unread: session.unread_message_count.unwrap_or(0),
            })
        })
        .collect();
    found.sort_by_key(|conversation| std::cmp::Reverse(conversation.last));
    Ok(found)
}

/// The account's group chats.
pub fn groups(session: &Session) -> Result<Vec<Group>> {
    let answer: proto::GetMyChatRoomGroupsResponse = session.connection.call(
        "ChatRoom.GetMyChatRoomGroups#1",
        &proto::GetMyChatRoomGroupsRequest {},
        true,
    )?;
    Ok(answer
        .chat_room_groups
        .into_iter()
        .filter_map(|pair| {
            let summary = pair.group_summary?;
            let group = summary.chat_group_id?;
            let room_id = summary
                .default_chat_id
                .or_else(|| summary.chat_rooms.first()?.chat_id)?;
            let room = summary
                .chat_rooms
                .iter()
                .find(|room| room.chat_id == Some(room_id));
            let acked = pair
                .user_chat_group_state
                .iter()
                .flat_map(|state| &state.user_chat_room_state)
                .find(|state| state.chat_id == Some(room_id))
                .and_then(|state| state.time_last_ack)
                .unwrap_or(0);
            let last = room.and_then(|room| {
                Some((
                    steamid_of(room.accountid_last_message?),
                    room.last_message.clone().unwrap_or_default(),
                    room.time_last_message.unwrap_or(0),
                ))
            });
            Some(Group {
                group,
                room: room_id,
                name: summary.chat_group_name.unwrap_or_default(),
                members_on: summary.active_member_count.unwrap_or(0),
                members: summary.top_members.into_iter().map(steamid_of).collect(),
                unread: last.as_ref().is_some_and(|(_, _, at)| *at > acked),
                last,
            })
        })
        .collect())
}

/// The newest `count` messages in a group's room, oldest first.
pub fn group_history(
    session: &Session,
    group: u64,
    room: u64,
    count: u32,
) -> Result<Vec<GroupMessage>> {
    let answer: proto::GetMessageHistoryResponse = session.connection.call(
        "ChatRoom.GetMessageHistory#1",
        &proto::GetMessageHistoryRequest {
            chat_group_id: Some(group),
            chat_id: Some(room),
            max_count: Some(count),
        },
        true,
    )?;
    let mut messages: Vec<(u32, u32, GroupMessage)> = answer
        .messages
        .into_iter()
        .filter(|message| !message.deleted.unwrap_or(false))
        .filter_map(|message| {
            let at = message.server_timestamp.unwrap_or(0);
            Some((
                at,
                message.ordinal.unwrap_or(0),
                GroupMessage {
                    group,
                    room,
                    sender: steamid_of(message.sender?),
                    text: message.message.filter(|text| !text.is_empty())?,
                    at,
                },
            ))
        })
        .collect();
    messages.sort_by_key(|(at, ordinal, _)| (*at, *ordinal));
    Ok(messages
        .into_iter()
        .map(|(_, _, message)| message)
        .collect())
}

/// Sends `text` to a group's room, as plain text.
pub fn send_group(session: &Session, group: u64, room: u64, text: &str) -> Result<GroupMessage> {
    let answer: proto::SendChatMessageResponse = session.connection.call(
        "ChatRoom.SendChatMessage#1",
        &proto::SendChatMessageRequest {
            chat_group_id: Some(group),
            chat_id: Some(room),
            message: Some(text.to_owned()),
            echo_to_sender: Some(true),
        },
        true,
    )?;
    Ok(GroupMessage {
        group,
        room,
        sender: session.steamid,
        text: answer
            .message_without_bb_code
            .or(answer.modified_message)
            .filter(|said| !said.is_empty())
            .unwrap_or_else(|| text.to_owned()),
        at: answer.server_timestamp.unwrap_or(0),
    })
}

/// Leaves a group chat.
pub fn leave_group(session: &Session, group: u64) -> Result<()> {
    let _: proto::LeaveChatRoomGroupResponse = session.connection.call(
        "ChatRoom.LeaveChatRoomGroup#1",
        &proto::LeaveChatRoomGroupRequest {
            chat_group_id: Some(group),
        },
        true,
    )?;
    Ok(())
}

/// Marks a group's room read up to `at`.
pub fn mark_group_read(session: &Session, group: u64, room: u64, at: u32) -> Result<()> {
    session.connection.notify(
        "ChatRoom.AckChatMessage#1",
        &proto::AckChatMessage {
            chat_group_id: Some(group),
            chat_id: Some(room),
            timestamp: Some(at),
        },
    )
}

/// A message that arrived, if `packet` is one.
pub fn read_event(packet: &Packet) -> Option<Incoming> {
    if packet.emsg != emsg::SERVICE_METHOD {
        return None;
    }
    match packet.header.target_job_name.as_deref()? {
        "FriendMessagesClient.IncomingMessage#1" => read_friend(packet).map(Incoming::Friend),
        "ChatRoomClient.NotifyIncomingChatMessage#1" => {
            let incoming: proto::IncomingChatMessage = packet.read().ok()?;
            Some(Incoming::Group(GroupMessage {
                group: incoming.chat_group_id?,
                room: incoming.chat_id?,
                sender: incoming.steamid_sender?,
                text: incoming
                    .message_no_bbcode
                    .filter(|text| !text.is_empty())
                    .or(incoming.message)
                    .filter(|text| !text.is_empty())?,
                at: incoming.timestamp.unwrap_or(0),
            }))
        }
        _ => None,
    }
}

fn read_friend(packet: &Packet) -> Option<Message> {
    let incoming: proto::IncomingFriendMessage = packet.read().ok()?;
    if incoming.chat_entry_type != Some(CHAT_MESSAGE) {
        return None;
    }
    Some(Message {
        friend: incoming.steamid_friend?,
        mine: incoming.local_echo.unwrap_or(false),
        text: incoming
            .message_no_bbcode
            .filter(|text| !text.is_empty())
            .or(incoming.message)?,
        at: incoming.rtime32_server_timestamp.unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message as _;

    #[test]
    fn an_arriving_message_is_read_and_typing_is_not() {
        let packet = |entry: i32, echo: bool| Packet {
            emsg: emsg::SERVICE_METHOD,
            header: proto::Header {
                target_job_name: Some("FriendMessagesClient.IncomingMessage#1".into()),
                ..Default::default()
            },
            body: proto::IncomingFriendMessage {
                steamid_friend: Some(76561197960287930),
                chat_entry_type: Some(entry),
                message: Some("[b]hi[/b]".into()),
                rtime32_server_timestamp: Some(1700000000),
                local_echo: Some(echo),
                message_no_bbcode: Some("hi".into()),
            }
            .encode_to_vec(),
        };
        let friend = |packet: &Packet| match read_event(packet) {
            Some(Incoming::Friend(message)) => Some(message),
            _ => None,
        };
        let message = friend(&packet(1, false)).unwrap();
        assert_eq!(message.text, "hi");
        assert!(!message.mine);
        assert!(friend(&packet(1, true)).unwrap().mine);
        assert_eq!(read_event(&packet(2, false)), None);
        assert_eq!(steamid_of(22202), 76561197960287930);
        assert_eq!(account_of(76561197960287930), 22202);
    }
}
