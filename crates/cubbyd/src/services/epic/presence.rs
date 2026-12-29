//! Epic's chat connection: the user's status as friends see it, friends'
//! own (on, away, playing what) live (decision 0016, amended), and
//! messages with friends (option DJ). Epic's chat keeps no history Cubby
//! can ask for, so a conversation is what this daemon saw while it ran.
//!
//! Epic's chat is XMPP over a WebSocket (RFC 7395) at
//! `xmpp-service-prod.ol.epicgames.com`, signed in with the Epic session's
//! token (SASL PLAIN). Epic takes only resource names of apps it knows;
//! Cubby signs in as the launcher it already is to Epic, on Linux
//! (`V2:launcher:LNX::…`). A thread keeps the connection: it pings each
//! minute, answers the server's pings, reads friends' presence, and sends
//! the user's status when it changes. Dropped, it waits and connects again
//! with a fresh token. "Appear offline" sends no presence at all, so
//! friends' live status isn't known then either.

use crate::service::Service;
use cubby_proto::{Event, OwnStatus, Presence, Response, Status};
use std::collections::HashMap;
use std::io::ErrorKind as IoKind;
use std::net::TcpStream;
use std::sync::mpsc;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

const HOST: &str = "xmpp-service-prod.ol.epicgames.com";
const DOMAIN: &str = "prod.ol.epicgames.com";
/// How often the connection is pinged, to keep it and notice it's gone.
const PING_EVERY: Duration = Duration::from_secs(60);
/// How long to wait before connecting again after it dropped.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Where the chosen status is kept, in the state folder.
const STATUS_FILE: &str = "epic-status.json";

/// What the chat thread is told.
#[derive(Debug)]
enum Command {
    Status(Status),
    /// A message to send, and where to say whether it went.
    Send {
        to: String,
        text: String,
        sent: mpsc::Sender<Result<(), String>>,
    },
    /// The preferences changed: friends and status may have been turned
    /// off, or on again.
    Reconsider,
}

/// Presence as the service holds it.
#[derive(Default, Debug)]
pub(crate) struct Presences {
    status: Option<Status>,
    connected: bool,
    /// Each friend's presence on each of their connections (a game and
    /// the launcher, say), by account and resource.
    friends: HashMap<String, HashMap<String, Presence>>,
    commands: Option<mpsc::Sender<Command>>,
    /// Messages with each friend since the daemon started, by account.
    chats: HashMap<String, Vec<cubby_proto::ChatMessage>>,
}

/// How many messages a conversation keeps.
const CHAT_KEEPS: usize = 200;

impl Presences {
    /// A friend's presence across their connections: playing first, then
    /// the most available.
    fn of(&self, account: &str) -> Option<Presence> {
        let rank = |presence: &Presence| {
            let status = match presence.status {
                Status::Online => 3,
                Status::Away => 1,
                Status::DoNotDisturb => 2,
                Status::Offline => 0,
            };
            (presence.activity.is_some(), status)
        };
        self.friends
            .get(account)?
            .values()
            .max_by_key(|presence| rank(presence))
            .cloned()
    }
}

/// Starts the chat thread.
pub(crate) fn start_presence(service: Arc<Service>) {
    let (commands, received) = mpsc::channel();
    service.presences().commands = Some(commands);
    let service = Arc::downgrade(&service);
    std::thread::Builder::new()
        .name("epic-chat".into())
        .spawn(move || run(service, received))
        .expect("the chat thread starts");
}

impl Service {
    /// Whether the user wants Epic's friends and status (Integrations).
    fn wants_chat(&self) -> bool {
        self.preferences()
            .get()
            .parts(cubby_core::Source::Epic)
            .friends
    }

    /// The preferences changed: the chat thread checks whether it's still
    /// wanted, or is wanted again.
    pub(crate) fn reconsider_chat(&self) {
        if let Some(commands) = &self.presences().commands {
            let _ = commands.send(Command::Reconsider);
        }
    }

    pub(crate) fn presences(&self) -> MutexGuard<'_, Presences> {
        crate::util::lock(&self.services.epic.presences)
    }

    /// The status the user chose, kept in the data folder; Online until
    /// they choose.
    fn chosen_status(&self) -> Status {
        if let Some(status) = self.presences().status {
            return status;
        }
        let kept = self
            .state()
            .and_then(|state| std::fs::read(state.join(STATUS_FILE)).ok())
            .and_then(|bytes| serde_json::from_slice::<KeptStatus>(&bytes).ok())
            .map_or(Status::Online, |kept| kept.status.into());
        self.presences().status = Some(kept);
        kept
    }

    fn own_status_now(&self) -> OwnStatus {
        let status = self.chosen_status();
        OwnStatus {
            status,
            connected: self.presences().connected,
        }
    }

    /// The user's status (`Request::OwnStatus`).
    pub(crate) fn own_status(&self) -> Response {
        Response::OwnStatus(self.own_status_now())
    }

    /// Shows the user as `status` and keeps it (`Request::SetStatus`).
    pub(crate) fn set_status(&self, status: Status) -> Result<Response, cubby_proto::Error> {
        if let Some(state) = self.state() {
            let kept = serde_json::to_vec(&KeptStatus {
                status: status.into(),
            })
            .unwrap_or_default();
            crate::disk::write_atomically(&state.join(STATUS_FILE), &kept).map_err(|err| {
                cubby_proto::Error::new(
                    cubby_proto::ErrorKind::Io,
                    format!("couldn’t keep the status: {err}"),
                )
            })?;
        }
        let commands = {
            let mut presences = self.presences();
            presences.status = Some(status);
            presences.commands.clone()
        };
        if let Some(commands) = commands {
            let _ = commands.send(Command::Status(status));
        }
        self.publish(Event::OwnStatusChanged(
            cubby_core::Source::Epic,
            self.own_status_now(),
        ));
        Ok(Response::Done)
    }

    /// The messages with a friend this daemon saw (`Request::Messages`).
    pub(crate) fn epic_messages(&self, account: &str) -> Response {
        Response::Messages(
            self.presences()
                .chats
                .get(account)
                .cloned()
                .unwrap_or_default(),
        )
    }

    /// The conversations this daemon saw (`Request::Conversations`), the
    /// latest first. Named by account: the window knows its friends' names.
    pub(crate) fn epic_conversations(&self) -> Response {
        let presences = self.presences();
        let mut found: Vec<cubby_proto::Conversation> = presences
            .chats
            .iter()
            .filter_map(|(account, messages)| {
                let last = messages.last()?.clone();
                Some(cubby_proto::Conversation {
                    chat: cubby_proto::Chat::Friend(epic_person(account.clone())),
                    name: account.clone(),
                    at: last.at,
                    last: Some(last),
                    unread: 0,
                    members_on: None,
                    members: Vec::new(),
                })
            })
            .collect();
        found.sort_by_key(|conversation| std::cmp::Reverse(conversation.at));
        Response::Conversations(found)
    }

    /// Sends a friend a message over the chat connection
    /// (`Request::SendMessage`).
    pub(crate) fn epic_send_message(
        &self,
        account: &str,
        text: &str,
    ) -> Result<Response, cubby_proto::Error> {
        let store =
            |message: String| cubby_proto::Error::new(cubby_proto::ErrorKind::Store, message);
        let commands = {
            let presences = self.presences();
            if !presences.connected {
                return Err(store("Not connected to Epic’s chat".into()));
            }
            presences.commands.clone()
        }
        .ok_or_else(|| store("Not connected to Epic’s chat".into()))?;
        let (sent, went) = mpsc::channel();
        commands
            .send(Command::Send {
                to: account.to_owned(),
                text: text.to_owned(),
                sent,
            })
            .map_err(|_| store("Epic’s chat isn’t running".into()))?;
        went.recv_timeout(Duration::from_secs(15))
            .map_err(|_| store("Epic’s chat didn’t answer".into()))?
            .map_err(store)?;
        self.chat_arrived(account.to_owned(), true, text.to_owned());
        Ok(Response::Done)
    }

    /// A message with a friend, kept and told to every window.
    fn chat_arrived(&self, account: String, mine: bool, text: String) {
        let message = cubby_proto::ChatMessage {
            mine,
            from: None,
            text,
            at: cubby_core::UnixTime::now(),
        };
        {
            let mut presences = self.presences();
            let chat = presences.chats.entry(account.clone()).or_default();
            chat.push(message.clone());
            if chat.len() > CHAT_KEEPS {
                chat.remove(0);
            }
        }
        self.publish(Event::Message {
            chat: cubby_proto::Chat::Friend(epic_person(account)),
            message,
        });
    }

    /// A friend's presence, if they're on and it's known.
    pub(crate) fn presence_of(&self, account: &str) -> Option<Presence> {
        self.presences().of(account)
    }

    fn set_connected(&self, connected: bool) {
        let changed = {
            let mut presences = self.presences();
            let changed = presences.connected != connected;
            presences.connected = connected;
            changed
        };
        if !connected {
            // Nothing is known of anyone while disconnected.
            let gone: Vec<String> = self.presences().friends.drain().map(|(id, _)| id).collect();
            for account in gone {
                self.publish(Event::PresenceChanged {
                    person: epic_person(account),
                    presence: None,
                });
            }
        }
        if changed {
            self.publish(Event::OwnStatusChanged(
                cubby_core::Source::Epic,
                self.own_status_now(),
            ));
        }
    }

    /// A friend's presence on one connection came, changed or went.
    fn presence_arrived(&self, account: String, resource: String, presence: Option<Presence>) {
        let (before, after) = {
            let mut presences = self.presences();
            let before = presences.of(&account);
            let entry = presences.friends.entry(account.clone()).or_default();
            match presence {
                Some(presence) => {
                    entry.insert(resource, presence);
                }
                None => {
                    entry.remove(&resource);
                }
            }
            if entry.is_empty() {
                presences.friends.remove(&account);
            }
            (before, presences.of(&account))
        };
        if before != after {
            self.publish(Event::PresenceChanged {
                person: epic_person(account),
                presence: after,
            });
        }
    }
}

/// An Epic account, as the protocol names people.
fn epic_person(id: String) -> cubby_proto::Person {
    cubby_proto::Person {
        source: cubby_core::Source::Epic,
        id,
    }
}

/// The status as kept on disk.
#[derive(serde::Serialize, serde::Deserialize)]
struct KeptStatus {
    status: KeptStatusValue,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
enum KeptStatusValue {
    Online,
    Away,
    DoNotDisturb,
    Offline,
}

impl From<Status> for KeptStatusValue {
    fn from(status: Status) -> Self {
        match status {
            Status::Online => KeptStatusValue::Online,
            Status::Away => KeptStatusValue::Away,
            Status::DoNotDisturb => KeptStatusValue::DoNotDisturb,
            Status::Offline => KeptStatusValue::Offline,
        }
    }
}

impl From<KeptStatusValue> for Status {
    fn from(status: KeptStatusValue) -> Self {
        match status {
            KeptStatusValue::Online => Status::Online,
            KeptStatusValue::Away => Status::Away,
            KeptStatusValue::DoNotDisturb => Status::DoNotDisturb,
            KeptStatusValue::Offline => Status::Offline,
        }
    }
}

fn run(service: std::sync::Weak<Service>, commands: mpsc::Receiver<Command>) {
    loop {
        let Some(live) = service.upgrade() else {
            return;
        };
        // Off in Integrations: not on Epic's chat at all, so friends see
        // the user as offline.
        let session = live
            .wants_chat()
            .then(|| live.fresh_session().ok().flatten())
            .flatten();
        let outcome = match session {
            Some(session) => connection(&live, &session, &commands),
            None => Err("signed out".to_owned()),
        };
        live.set_connected(false);
        if let Err(err) = outcome
            && err != "signed out"
        {
            eprintln!("cubbyd: Epic’s chat connection dropped: {err}");
        }
        drop(live);
        // Wait, or go again at once when the status changes.
        match commands.recv_timeout(RETRY_AFTER) {
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// One connection, until it drops.
fn connection(
    service: &Service,
    session: &cubby_epic::Session,
    commands: &mpsc::Receiver<Command>,
) -> Result<(), String> {
    let fail = |err: &dyn std::fmt::Display| err.to_string();
    let tcp = TcpStream::connect((HOST, 443)).map_err(|err| fail(&err))?;
    let timeouts = tcp.try_clone().map_err(|err| fail(&err))?;
    timeouts
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|err| fail(&err))?;
    let mut request =
        tungstenite::client::IntoClientRequest::into_client_request(format!("wss://{HOST}//"))
            .map_err(|err| fail(&err))?;
    request.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        tungstenite::http::HeaderValue::from_static("xmpp"),
    );
    let (mut socket, _) = tungstenite::client_tls_with_config(
        request,
        tcp,
        None,
        Some(tungstenite::Connector::Rustls(tls())),
    )
    .map_err(|err| fail(&err))?;

    let open = format!(
        r#"<open xmlns="urn:ietf:params:xml:ns:xmpp-framing" to="{DOMAIN}" version="1.0"/>"#
    );
    send(&mut socket, &open)?;
    until(&mut socket, |stanza| {
        stanza.contains("<stream:features") || stanza.contains("mechanisms")
    })?;
    let plain =
        base64_encode(format!("\0{}\0{}", session.account_id, session.access_token).as_bytes());
    send(
        &mut socket,
        &format!(
            r#"<auth xmlns="urn:ietf:params:xml:ns:xmpp-sasl" mechanism="PLAIN">{plain}</auth>"#
        ),
    )?;
    let auth = until(&mut socket, |stanza| {
        stanza.contains("<success") || stanza.contains("<failure")
    })?;
    if !auth.contains("<success") {
        return Err("Epic’s chat refused the sign-in".into());
    }
    send(&mut socket, &open)?;
    until(&mut socket, |stanza| stanza.contains("bind"))?;
    send(
        &mut socket,
        &format!(
            r#"<iq type="set" id="bind"><bind xmlns="urn:ietf:params:xml:ns:xmpp-bind"><resource>V2:launcher:LNX::{}</resource></bind></iq>"#,
            resource_id()
        ),
    )?;
    let bound = until(&mut socket, |stanza| {
        stanza.contains("id=\"bind\"") || stanza.contains("id='bind'")
    })?;
    if !bound.contains("<jid") {
        return Err("Epic’s chat refused the session".into());
    }
    send(
        &mut socket,
        r#"<iq type="set" id="session"><session xmlns="urn:ietf:params:xml:ns:xmpp-session"/></iq>"#,
    )?;
    // Asking for the contact list makes this an interested session, which
    // Epic's chat then tells friends' presence.
    send(
        &mut socket,
        r#"<iq type="get" id="roster"><query xmlns="jabber:iq:roster"/></iq>"#,
    )?;
    let mut status = service.chosen_status();
    send(&mut socket, &presence_stanza(status))?;
    service.set_connected(true);

    // From here, short reads, so commands and pings get their turn.
    timeouts
        .set_read_timeout(Some(Duration::from_secs(1)))
        .map_err(|err| fail(&err))?;
    let mut pinged = Instant::now();
    let mut pings = 0u64;
    loop {
        match commands.try_recv() {
            Ok(Command::Status(new)) => {
                if new != status {
                    // Coming back from "appear offline", or going to it.
                    if new == Status::Offline {
                        send(&mut socket, r#"<presence type="unavailable"/>"#)?;
                    } else {
                        send(&mut socket, &presence_stanza(new))?;
                    }
                    status = new;
                }
            }
            Ok(Command::Send { to, text, sent }) => {
                let stanza = format!(
                    r#"<message type="chat" to="{}@{DOMAIN}"><body>{}</body></message>"#,
                    escape(&to),
                    escape(&text)
                );
                let result = send(&mut socket, &stanza);
                let _ = sent.send(result.clone());
                result?;
            }
            Ok(Command::Reconsider) => {
                if !service.wants_chat() {
                    let _ = send(&mut socket, r#"<presence type="unavailable"/>"#);
                    return Ok(());
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
        }
        if pinged.elapsed() >= PING_EVERY {
            pings += 1;
            send(
                &mut socket,
                &format!(r#"<iq type="get" id="ping-{pings}"><ping xmlns="urn:xmpp:ping"/></iq>"#),
            )?;
            pinged = Instant::now();
        }
        let Some(stanza) = read(&mut socket)? else {
            continue;
        };
        if stanza.starts_with("<close") {
            return Err("Epic’s chat closed the connection".into());
        }
        if let Some(stanza) = parse(&stanza) {
            match stanza {
                Stanza::Ping { id, from } => {
                    let (id, from) = (escape(&id), escape(&from));
                    send(
                        &mut socket,
                        &format!(r#"<iq type="result" id="{id}" to="{from}"/>"#),
                    )?;
                }
                Stanza::Presence {
                    account,
                    resource,
                    presence,
                } => {
                    if account != session.account_id {
                        service.presence_arrived(account, resource, presence);
                    }
                }
                Stanza::Message { account, text } => {
                    if account != session.account_id {
                        service.chat_arrived(account, false, text);
                    }
                }
            }
        }
    }
}

/// TLS with ring and the Mozilla roots, as Cubby's HTTPS uses
/// (decision 0002).
fn tls() -> Arc<rustls::ClientConfig> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    Arc::new(
        rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth(),
    )
}

/// A resource name's random part: 32 hex digits, as Epic's own clients use.
fn resource_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = rustix_random(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// Random bytes from the kernel.
fn rustix_random(buffer: &mut [u8]) -> std::io::Result<()> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")?.read_exact(buffer)
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The user's presence, as Epic's launcher sends it.
fn presence_stanza(status: Status) -> String {
    let show = match status {
        Status::Online | Status::Offline => "",
        Status::Away => "<show>away</show>",
        Status::DoNotDisturb => "<show>dnd</show>",
    };
    if status == Status::Offline {
        // Signed in, but shown to no one.
        return r#"<presence type="unavailable"/>"#.to_owned();
    }
    let json = serde_json::json!({
        "Status": "",
        "bIsPlaying": false,
        "bIsJoinable": false,
        "bHasVoiceSupport": false,
        "SessionId": "",
        "Properties": {},
    });
    format!(
        "<presence>{show}<status>{}</status></presence>",
        escape(&json.to_string())
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn send(socket: &mut Socket, text: &str) -> Result<(), String> {
    socket
        .send(Message::text(text.to_owned()))
        .map_err(|err| err.to_string())
}

/// The next stanza, or `None` if none came within the read timeout.
fn read(socket: &mut Socket) -> Result<Option<String>, String> {
    match socket.read() {
        Ok(Message::Text(text)) => Ok(Some(text.to_string())),
        Ok(Message::Binary(bytes)) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Ok(Message::Close(_)) => Err("Epic’s chat closed the connection".into()),
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(err))
            if matches!(err.kind(), IoKind::WouldBlock | IoKind::TimedOut) =>
        {
            Ok(None)
        }
        Err(err) => Err(err.to_string()),
    }
}

/// Reads until a stanza `wanted` says is the one, returning it.
fn until(socket: &mut Socket, wanted: impl Fn(&str) -> bool) -> Result<String, String> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(30) {
        if let Some(stanza) = read(socket)? {
            if stanza.starts_with("<close") {
                return Err("Epic’s chat closed the connection".into());
            }
            if wanted(&stanza) {
                return Ok(stanza);
            }
        }
    }
    Err("Epic’s chat didn’t answer".into())
}

/// The stanzas the connection acts on.
#[derive(Debug, PartialEq)]
enum Stanza {
    /// The server checking the connection.
    Ping { id: String, from: String },
    /// A friend's connection came, changed or went (`None`).
    Presence {
        account: String,
        resource: String,
        presence: Option<Presence>,
    },
    /// A friend's message.
    Message { account: String, text: String },
}

/// Reads one stanza: an iq ping, or a presence.
fn parse(stanza: &str) -> Option<Stanza> {
    use quick_xml::Reader;
    use quick_xml::events::Event as Xml;
    let mut reader = Reader::from_str(stanza);
    let mut root: Option<(String, HashMap<String, String>)> = None;
    let mut inside: Vec<String> = Vec::new();
    let show = inner(stanza, "show");
    let status_json = inner(stanza, "status");
    let mut ping = false;
    loop {
        match reader.read_event().ok()? {
            Xml::Start(tag) | Xml::Empty(tag) if root.is_none() => {
                let name = String::from_utf8_lossy(tag.local_name().as_ref()).into_owned();
                let attributes = tag
                    .attributes()
                    .flatten()
                    .map(|attribute| {
                        (
                            String::from_utf8_lossy(attribute.key.local_name().as_ref())
                                .into_owned(),
                            attribute
                                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                .map(|value| value.into_owned())
                                .unwrap_or_default(),
                        )
                    })
                    .collect();
                root = Some((name.clone(), attributes));
                inside.push(name);
            }
            Xml::Start(tag) => {
                inside.push(String::from_utf8_lossy(tag.local_name().as_ref()).into_owned());
            }
            Xml::Empty(tag) => {
                if tag.local_name().as_ref() == b"ping" {
                    ping = true;
                }
            }
            Xml::End(_) => {
                inside.pop();
            }
            Xml::Eof => break,
            _ => {}
        }
    }
    let (name, attributes) = root?;
    match name.as_str() {
        "iq" if ping && attributes.get("type").map(String::as_str) == Some("get") => {
            Some(Stanza::Ping {
                id: attributes.get("id")?.clone(),
                from: attributes.get("from").cloned().unwrap_or_default(),
            })
        }
        "message" => {
            if attributes.get("type").map(String::as_str) != Some("chat") {
                return None;
            }
            let account = attributes.get("from")?.split_once('@')?.0.to_owned();
            Some(Stanza::Message {
                account,
                text: inner(stanza, "body")?,
            })
        }
        "presence" => {
            let from = attributes.get("from")?;
            let (account, resource) = from.split_once('@').map(|(account, rest)| {
                (
                    account.to_owned(),
                    rest.split_once('/')
                        .map(|(_, resource)| resource.to_owned())
                        .unwrap_or_default(),
                )
            })?;
            if attributes.get("type").map(String::as_str) == Some("unavailable") {
                return Some(Stanza::Presence {
                    account,
                    resource,
                    presence: None,
                });
            }
            let status = match show.as_deref() {
                Some("away" | "xa") => Status::Away,
                Some("dnd") => Status::DoNotDisturb,
                _ => Status::Online,
            };
            Some(Stanza::Presence {
                account,
                resource,
                presence: Some(Presence {
                    status,
                    activity: status_json.as_deref().and_then(activity),
                    detail: None,
                    join: false,
                }),
            })
        }
        _ => None,
    }
}

/// The text of a stanza's first `<name>` element, unescaped, whatever its
/// attributes or namespace, and its CDATA too.
fn inner(stanza: &str, name: &str) -> Option<String> {
    use quick_xml::Reader;
    use quick_xml::events::Event as Xml;
    let mut reader = Reader::from_str(stanza);
    let mut text: Option<String> = None;
    loop {
        match reader.read_event().ok()? {
            Xml::Start(tag) if text.is_none() && tag.local_name().as_ref() == name.as_bytes() => {
                text = Some(String::new());
            }
            Xml::Empty(tag) if text.is_none() && tag.local_name().as_ref() == name.as_bytes() => {
                return Some(String::new());
            }
            Xml::Text(part) => {
                if let Some(text) = &mut text {
                    text.push_str(&part.xml10_content().ok()?);
                }
            }
            Xml::GeneralRef(entity) => {
                if let Some(text) = &mut text {
                    let entity = String::from_utf8_lossy(&entity);
                    text.push_str(match entity.as_ref() {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => "",
                    });
                }
            }
            Xml::CData(part) => {
                if let Some(text) = &mut text {
                    text.push_str(&String::from_utf8_lossy(&part));
                }
            }
            Xml::End(tag) if text.is_some() && tag.local_name().as_ref() == name.as_bytes() => {
                return text;
            }
            Xml::Eof => return None,
            _ => {}
        }
    }
}

/// What a presence's status says someone is doing: its own words
/// ("Battle Royale Lobby - 1 / 4"), or "Playing" its product.
fn activity(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let said = value
        .get("Status")
        .and_then(|status| status.as_str())
        .map(str::trim)
        .filter(|status| !status.is_empty());
    if let Some(said) = said {
        return Some(said.to_owned());
    }
    let playing = value
        .get("bIsPlaying")
        .and_then(|playing| playing.as_bool())
        .unwrap_or(false);
    let product = value
        .get("ProductName")
        .and_then(|product| product.as_str())
        .filter(|product| !product.is_empty());
    (playing).then(|| {
        product.map_or_else(
            || "Playing".to_owned(),
            |product| format!("Playing {product}"),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_friends_message_is_read() {
        let stanza = r#"<message type="chat" from="abc123@prod.ol.epicgames.com/V2:Fortnite:WIN::1" to="me@prod.ol.epicgames.com"><body>gg &amp; see you</body></message>"#;
        assert_eq!(
            parse(stanza),
            Some(Stanza::Message {
                account: "abc123".into(),
                text: "gg & see you".into(),
            })
        );
        // Errors and group chat aren't conversations.
        assert_eq!(
            parse(
                r#"<message type="error" from="x@prod.ol.epicgames.com"><body>no</body></message>"#
            ),
            None
        );
    }

    #[test]
    fn an_element_s_text_is_read_whatever_its_attributes() {
        let stanza = r#"<presence><show xmlns="jabber:client">away</show><status><![CDATA[{"Status":"a & b"}]]></status><body>x &amp; &lt;y&gt;</body></presence>"#;
        assert_eq!(inner(stanza, "show").as_deref(), Some("away"));
        assert_eq!(
            inner(stanza, "status").as_deref(),
            Some(r#"{"Status":"a & b"}"#)
        );
        assert_eq!(inner(stanza, "body").as_deref(), Some("x & <y>"));
        assert_eq!(inner(stanza, "missing"), None);
    }

    #[test]
    fn presence_stanzas_read() {
        let online = r#"<presence xmlns="jabber:client" from="abc@prod.ol.epicgames.com/V2:Fortnite:WIN::X" to="me@prod.ol.epicgames.com"><status>{"Status":"Battle Royale Lobby - 1 / 4","bIsPlaying":true}</status></presence>"#;
        assert_eq!(
            parse(online),
            Some(Stanza::Presence {
                account: "abc".into(),
                resource: "V2:Fortnite:WIN::X".into(),
                presence: Some(Presence {
                    status: Status::Online,
                    activity: Some("Battle Royale Lobby - 1 / 4".into()),
                    detail: None,
                    join: false,
                }),
            })
        );
        let away = r#"<presence from="abc@prod.ol.epicgames.com/V2:launcher:WIN::Y"><show>away</show><status>{"Status":"","bIsPlaying":false}</status></presence>"#;
        assert!(matches!(
            parse(away),
            Some(Stanza::Presence {
                presence: Some(Presence {
                    status: Status::Away,
                    activity: None,
                    detail: None,
                    join: false,
                }),
                ..
            })
        ));
        let gone =
            r#"<presence type="unavailable" from="abc@prod.ol.epicgames.com/V2:launcher:WIN::Y"/>"#;
        assert!(matches!(
            parse(gone),
            Some(Stanza::Presence { presence: None, .. })
        ));
        let ping = r#"<iq type="get" id="p1" from="prod.ol.epicgames.com"><ping xmlns="urn:xmpp:ping"/></iq>"#;
        assert_eq!(
            parse(ping),
            Some(Stanza::Ping {
                id: "p1".into(),
                from: "prod.ol.epicgames.com".into(),
            })
        );
    }

    #[test]
    fn activity_says_what_theyre_doing() {
        assert_eq!(
            activity(r#"{"Status":"","bIsPlaying":true,"ProductName":"Fortnite"}"#).as_deref(),
            Some("Playing Fortnite")
        );
        assert_eq!(activity(r#"{"Status":"","bIsPlaying":false}"#), None);
        assert_eq!(
            activity(r#"{"Status":"In the lobby"}"#).as_deref(),
            Some("In the lobby")
        );
    }

    #[test]
    fn a_friends_best_connection_shows() {
        let mut presences = Presences::default();
        let entry = presences.friends.entry("a".into()).or_default();
        entry.insert(
            "launcher".into(),
            Presence {
                status: Status::Away,
                activity: None,
                detail: None,
                join: false,
            },
        );
        entry.insert(
            "game".into(),
            Presence {
                status: Status::Online,
                activity: Some("Playing X".into()),
                detail: None,
                join: false,
            },
        );
        assert_eq!(
            presences.of("a").and_then(|p| p.activity).as_deref(),
            Some("Playing X")
        );
        assert_eq!(presences.of("b"), None);
    }

    #[test]
    fn the_users_presence_is_sent_as_epics_launcher_sends_it() {
        assert!(presence_stanza(Status::Online).starts_with("<presence><status>"));
        assert!(presence_stanza(Status::Away).contains("<show>away</show>"));
        assert!(presence_stanza(Status::DoNotDisturb).contains("<show>dnd</show>"));
        assert_eq!(
            presence_stanza(Status::Offline),
            r#"<presence type="unavailable"/>"#
        );
    }
}
