//! A connection to one of Steam's connection managers (CMs), the servers
//! the Steam client keeps a session with. Over a WebSocket (WSS), as Steam's
//! own web clients use: TLS gives the encryption, so there's no handshake of
//! Valve's own.
//!
//! Every message is `u32 EMsg | 0x80000000`, `u32` header length, a protobuf
//! [`Header`] and a protobuf body. A request carries a job id
//! (`jobid_source`) its answer names (`jobid_target`); service methods
//! ("Authentication.BeginAuthSessionViaQR#1") travel as
//! `ServiceMethodCallFromClient`, named in the header. Steam bundles
//! messages into one (`Multi`, gzipped), which are unpacked here.
//!
//! A few old messages have no protobuf form: they carry Valve's fixed
//! "extended" header instead ([`EXTENDED_HEADER`] bytes) and a body of
//! plain fields ([`Connection::request_extended`]).
//!
//! One thread owns the socket: it sends what's queued, reads what comes,
//! and hands each message to whoever waits for it (by job, or by kind), or
//! else to [`Connection::events`].

use crate::proto::{self, Header, emsg};
use crate::{Error, Result};
use prost::Message as _;
use std::collections::HashMap;
use std::io::{ErrorKind as IoKind, Read};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

/// The message Steam sends when it signs a session off (`ClientLoggedOff`).
pub const LOGGED_OFF: u32 = 757;

/// The protocol version Steam's own client sends.
pub(crate) const PROTOCOL_VERSION: u32 = 65580;

/// Marks a message whose header is a protobuf.
const PROTO_MASK: u32 = 0x8000_0000;

/// The length of the extended header old messages carry
/// (`ExtendedClientMsgHdr` in SteamKit's `header.steamd`): `u32` EMsg, `u8`
/// header size, `u16` version (2), `u64` target and source jobs, `u8`
/// canary (239), `u64` SteamID, `i32` session.
const EXTENDED_HEADER: usize = 36;
/// The extended header's version and canary.
const EXTENDED_VERSION: u16 = 2;
const EXTENDED_CANARY: u8 = 239;

/// How long an answer may take.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

/// How long the socket thread waits for something to read before sending
/// what's queued.
const POLL: Duration = Duration::from_millis(50);

/// One message, as it came.
#[derive(Debug, Clone)]
pub struct Packet {
    /// Which message it is.
    pub emsg: u32,
    pub(crate) header: Header,
    /// Its body: protobuf, or plain fields for an extended message.
    pub body: Vec<u8>,
}

impl Packet {
    /// Steam's result for it (1 is OK).
    pub(crate) fn eresult(&self) -> i32 {
        self.header.eresult.unwrap_or(1)
    }

    pub(crate) fn read<M: prost::Message + Default>(&self) -> Result<M> {
        M::decode(self.body.as_slice()).map_err(|err| Error::Protocol(err.to_string()))
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

struct Shared {
    outgoing: Mutex<mpsc::Sender<Vec<u8>>>,
    /// Waiting for an answer, by job.
    jobs: Mutex<HashMap<u64, mpsc::Sender<Packet>>>,
    /// Waiting for a message of a kind.
    kinds: Mutex<Vec<(u32, mpsc::Sender<Packet>)>>,
    steamid: AtomicU64,
    session: AtomicI32,
    next_job: AtomicU64,
    open: AtomicBool,
}

/// A connection to a CM, open until dropped or the server closes it.
#[derive(Clone)]
pub struct Connection {
    shared: Arc<Shared>,
    events: Arc<Mutex<mpsc::Receiver<Packet>>>,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("open", &self.is_open())
            .finish()
    }
}

/// The WebSocket CMs, least loaded first, from Steam's directory.
pub(crate) fn servers() -> Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Directory {
        response: List,
    }
    #[derive(serde::Deserialize)]
    struct List {
        serverlist: Vec<Server>,
    }
    #[derive(serde::Deserialize)]
    struct Server {
        endpoint: String,
        r#type: String,
    }
    let text = crate::http::agent()
        .get("https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid=0&cmtype=websockets")
        .call()
        .map_err(crate::http::error)?
        .body_mut()
        .read_to_string()
        .map_err(crate::http::error)?;
    let directory: Directory =
        serde_json::from_str(&text).map_err(|err| Error::Protocol(err.to_string()))?;
    Ok(directory
        .response
        .serverlist
        .into_iter()
        .filter(|server| server.r#type == "websockets")
        .map(|server| server.endpoint)
        .collect())
}

impl Connection {
    /// Connects to one of Steam's CMs, trying the next if one won't take
    /// the connection, and says hello.
    pub fn open() -> Result<Connection> {
        let servers = servers()?;
        let mut last = Error::Network("Steam listed no servers".into());
        for endpoint in servers.iter().take(4) {
            match Connection::open_at(endpoint) {
                Ok(connection) => return Ok(connection),
                Err(err) => last = err,
            }
        }
        Err(last)
    }

    fn open_at(endpoint: &str) -> Result<Connection> {
        let network = |err: &dyn std::fmt::Display| Error::Network(err.to_string());
        let (host, port) = endpoint
            .rsplit_once(':')
            .and_then(|(host, port)| Some((host, port.parse::<u16>().ok()?)))
            .ok_or_else(|| Error::Protocol(format!("odd server address {endpoint}")))?;
        let tcp = TcpStream::connect((host, port)).map_err(|err| network(&err))?;
        tcp.set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|err| network(&err))?;
        let timeouts = tcp.try_clone().map_err(|err| network(&err))?;
        let request = tungstenite::client::IntoClientRequest::into_client_request(format!(
            "wss://{endpoint}/cmsocket/"
        ))
        .map_err(|err| network(&err))?;
        let (socket, _) = tungstenite::client_tls_with_config(
            request,
            tcp,
            None,
            Some(tungstenite::Connector::Rustls(crate::http::tls())),
        )
        .map_err(|err| network(&err))?;
        timeouts
            .set_read_timeout(Some(POLL))
            .map_err(|err| network(&err))?;

        let (outgoing, queued) = mpsc::channel();
        let (deliver, events) = mpsc::channel();
        let shared = Arc::new(Shared {
            outgoing: Mutex::new(outgoing),
            jobs: Mutex::new(HashMap::new()),
            kinds: Mutex::new(Vec::new()),
            steamid: AtomicU64::new(0),
            session: AtomicI32::new(0),
            next_job: AtomicU64::new(1),
            open: AtomicBool::new(true),
        });
        let pump = shared.clone();
        std::thread::Builder::new()
            .name("steam-cm".into())
            .spawn(move || run(socket, &pump, &queued, &deliver))
            .map_err(|err| network(&err))?;
        let connection = Connection {
            shared,
            events: Arc::new(Mutex::new(events)),
        };
        connection.send(
            emsg::CLIENT_HELLO,
            &proto::Hello {
                protocol_version: Some(PROTOCOL_VERSION),
            },
        )?;
        Ok(connection)
    }

    /// Whether the server still has the connection.
    pub fn is_open(&self) -> bool {
        self.shared.open.load(Ordering::SeqCst)
    }

    /// Whether anything besides the socket's thread and `besides` others
    /// still holds the connection.
    pub(crate) fn held_beyond(&self, besides: usize) -> bool {
        Arc::strong_count(&self.shared) > besides + 1
    }

    /// The account's id once signed on, else 0.
    pub fn steamid(&self) -> u64 {
        self.shared.steamid.load(Ordering::SeqCst)
    }

    pub(crate) fn set_session(&self, steamid: u64, session: i32) {
        self.shared.steamid.store(steamid, Ordering::SeqCst);
        self.shared.session.store(session, Ordering::SeqCst);
    }

    /// Messages nobody was waiting for (friends' changes, being signed out
    /// elsewhere), as they come; `None` once the connection is gone.
    pub fn next_event(&self, within: Duration) -> Option<Packet> {
        let events = self.events.lock().unwrap_or_else(|p| p.into_inner());
        events.recv_timeout(within).ok()
    }

    /// Sends `body` as an `emsg` message, with no answer to wait for.
    pub(crate) fn send(&self, emsg: u32, body: &impl prost::Message) -> Result<()> {
        self.send_with(emsg, self.header(None, None), body)
    }

    fn header(&self, job: Option<u64>, method: Option<&str>) -> Header {
        let steamid = self.steamid();
        let session = self.shared.session.load(Ordering::SeqCst);
        Header {
            steamid: (steamid != 0).then_some(steamid),
            client_sessionid: (session != 0).then_some(session),
            jobid_source: job,
            target_job_name: method.map(str::to_owned),
            realm: method.map(|_| 1),
            ..Header::default()
        }
    }

    fn send_with(&self, emsg: u32, header: Header, body: &impl prost::Message) -> Result<()> {
        if !self.is_open() {
            return Err(Error::Network("the connection to Steam closed".into()));
        }
        let header = header.encode_to_vec();
        let body = body.encode_to_vec();
        let mut packet = Vec::with_capacity(8 + header.len() + body.len());
        packet.extend_from_slice(&(emsg | PROTO_MASK).to_le_bytes());
        packet.extend_from_slice(&(header.len() as u32).to_le_bytes());
        packet.extend_from_slice(&header);
        packet.extend_from_slice(&body);
        self.shared
            .outgoing
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(packet)
            .map_err(|_| Error::Network("the connection to Steam closed".into()))
    }

    /// Waits for the next message of kind `emsg`, which must be asked for
    /// with [`Connection::expect`] before what makes it come is sent.
    pub(crate) fn expect(&self, emsg: u32) -> mpsc::Receiver<Packet> {
        let (sender, receiver) = mpsc::channel();
        self.shared
            .kinds
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((emsg, sender));
        receiver
    }

    /// Calls a service method (`"Player.GetOwnedGames#1"`) and waits for its
    /// answer. `signed_in`: as the account (else before signing on).
    /// Sends a service method that has no answer (a notification).
    pub(crate) fn notify(&self, method: &str, request: &impl prost::Message) -> Result<()> {
        self.send_with(
            emsg::SERVICE_METHOD_CALL_FROM_CLIENT,
            self.header(None, Some(method)),
            request,
        )
    }

    pub(crate) fn call<Answer: prost::Message + Default>(
        &self,
        method: &str,
        request: &impl prost::Message,
        signed_in: bool,
    ) -> Result<Answer> {
        let job = self.shared.next_job.fetch_add(1, Ordering::SeqCst);
        let (sender, answers) = mpsc::channel();
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(job, sender);
        let kind = if signed_in {
            emsg::SERVICE_METHOD_CALL_FROM_CLIENT
        } else {
            emsg::SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED
        };
        let mut header = self.header(Some(job), Some(method));
        if !signed_in {
            header.steamid = None;
            header.client_sessionid = None;
        }
        let sent = self.send_with(kind, header, request);
        let answer = sent
            .and_then(|()| wait(&answers, ANSWER_WITHIN))
            .map_err(|err| match err {
                Error::Network(why) => Error::Network(format!("{method}: {why}")),
                err => err,
            });
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&job);
        let answer = answer?;
        match answer.eresult() {
            1 => answer.read(),
            result => Err(Error::Refused {
                result,
                message: answer.header.error_message.clone().unwrap_or_default(),
            }),
        }
    }

    /// Sends `body` as an `emsg` request and gathers its answers, each
    /// read by `answer`, while it says more are coming.
    pub(crate) fn request<Answer: prost::Message + Default>(
        &self,
        emsg: u32,
        body: &impl prost::Message,
        more_after: impl Fn(&Answer) -> bool,
    ) -> Result<Vec<Answer>> {
        let job = self.shared.next_job.fetch_add(1, Ordering::SeqCst);
        let (sender, answers) = mpsc::channel();
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(job, sender);
        let gathered = (|| {
            self.send_with(emsg, self.header(Some(job), None), body)?;
            let mut gathered = Vec::new();
            loop {
                let packet = wait(&answers, ANSWER_WITHIN)?;
                let answer: Answer = packet.read()?;
                let more = more_after(&answer);
                gathered.push(answer);
                if !more {
                    return Ok(gathered);
                }
            }
        })();
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&job);
        gathered
    }

    /// Sends an old message with no protobuf form: `body`, its plain
    /// fields, under the extended header; waits for its one answer, whose
    /// body is plain fields too.
    pub(crate) fn request_extended(&self, emsg: u32, body: &[u8]) -> Result<Packet> {
        if !self.is_open() {
            return Err(Error::Network("the connection to Steam closed".into()));
        }
        let job = self.shared.next_job.fetch_add(1, Ordering::SeqCst);
        let (sender, answers) = mpsc::channel();
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(job, sender);
        let packet = extended(
            emsg,
            job,
            self.steamid(),
            self.shared.session.load(Ordering::SeqCst),
            body,
        );
        let answer = self
            .shared
            .outgoing
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(packet)
            .map_err(|_| Error::Network("the connection to Steam closed".into()))
            .and_then(|()| wait(&answers, ANSWER_WITHIN));
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&job);
        answer
    }

    /// Closes the connection.
    pub fn close(&self) {
        self.shared.open.store(false, Ordering::SeqCst);
    }
}

/// The next answer on `answers`, within `within`.
pub(crate) fn wait(answers: &mpsc::Receiver<Packet>, within: Duration) -> Result<Packet> {
    answers.recv_timeout(within).map_err(|err| match err {
        mpsc::RecvTimeoutError::Timeout => Error::Network("Steam didn't answer in time".into()),
        mpsc::RecvTimeoutError::Disconnected => {
            Error::Network("the connection to Steam closed".into())
        }
    })
}

/// The socket's thread: sends what's queued, reads and delivers, until the
/// connection closes or every [`Connection`] is gone.
fn run(
    mut socket: Socket,
    shared: &Arc<Shared>,
    queued: &mpsc::Receiver<Vec<u8>>,
    events: &mpsc::Sender<Packet>,
) {
    while shared.open.load(Ordering::SeqCst) && Arc::strong_count(shared) > 1 {
        let mut failed = false;
        while let Ok(packet) = queued.try_recv() {
            if socket.send(Message::binary(packet)).is_err() {
                failed = true;
                break;
            }
        }
        if failed {
            break;
        }
        match socket.read() {
            Ok(Message::Binary(bytes)) => {
                for packet in unpack(&bytes) {
                    deliver(shared, events, packet);
                }
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(err))
                if matches!(err.kind(), IoKind::WouldBlock | IoKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    shared.open.store(false, Ordering::SeqCst);
    let _ = socket.close(None);
    // Whoever still waits learns the connection is gone.
    shared
        .jobs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    shared
        .kinds
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
}

fn deliver(shared: &Shared, events: &mpsc::Sender<Packet>, packet: Packet) {
    if let Some(job) = packet.header.jobid_target.filter(|job| *job != u64::MAX) {
        let waiting = shared
            .jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&job)
            .cloned();
        if let Some(waiting) = waiting {
            let _ = waiting.send(packet);
            return;
        }
        // An answer whose call gave up waiting: Steam was slower than
        // ANSWER_WITHIN, rather than silent.
        eprintln!(
            "cubby-steam: an answer (message {}, {}) came for job {job} after its call gave up",
            packet.emsg,
            packet
                .header
                .target_job_name
                .as_deref()
                .unwrap_or("no method named"),
        );
    }
    let mut kinds = shared.kinds.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(at) = kinds.iter().position(|(kind, _)| *kind == packet.emsg) {
        let (_, waiting) = kinds.remove(at);
        let _ = waiting.send(packet);
        return;
    }
    drop(kinds);
    let _ = events.send(packet);
}

/// The messages in one WebSocket frame: itself, or those a `Multi` bundles.
pub(crate) fn unpack(bytes: &[u8]) -> Vec<Packet> {
    let Some(packet) = parse(bytes) else {
        return Vec::new();
    };
    if packet.emsg != emsg::MULTI {
        return vec![packet];
    }
    let Ok(multi) = packet.read::<proto::Multi>() else {
        return Vec::new();
    };
    let body = multi.message_body.unwrap_or_default();
    let body = if multi.size_unzipped.unwrap_or(0) > 0 {
        let mut unzipped = Vec::new();
        if flate2::read::GzDecoder::new(body.as_slice())
            .read_to_end(&mut unzipped)
            .is_err()
        {
            return Vec::new();
        }
        unzipped
    } else {
        body
    };
    let mut packets = Vec::new();
    let mut rest = body.as_slice();
    while rest.len() >= 4 {
        let length = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let Some(inner) = rest.get(4..4 + length) else {
            break;
        };
        packets.extend(unpack(inner));
        rest = &rest[4 + length..];
    }
    packets
}

/// An old message, `body` under the extended header, as job `job`.
fn extended(emsg: u32, job: u64, steamid: u64, session: i32, body: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(EXTENDED_HEADER + body.len());
    packet.extend_from_slice(&emsg.to_le_bytes());
    packet.push(EXTENDED_HEADER as u8);
    packet.extend_from_slice(&EXTENDED_VERSION.to_le_bytes());
    packet.extend_from_slice(&u64::MAX.to_le_bytes());
    packet.extend_from_slice(&job.to_le_bytes());
    packet.push(EXTENDED_CANARY);
    packet.extend_from_slice(&steamid.to_le_bytes());
    packet.extend_from_slice(&session.to_le_bytes());
    packet.extend_from_slice(body);
    packet
}

/// One message from its bytes: a protobuf one, or an old one under the
/// extended header, whose jobs and SteamID go into a [`Header`] as a
/// protobuf one's would.
fn parse(bytes: &[u8]) -> Option<Packet> {
    let kind = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
    if kind & PROTO_MASK == 0 {
        return parse_extended(kind, bytes);
    }
    let length = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let header = Header::decode(bytes.get(8..8 + length)?).ok()?;
    Some(Packet {
        emsg: kind & !PROTO_MASK,
        header,
        body: bytes.get(8 + length..)?.to_vec(),
    })
}

fn parse_extended(kind: u32, bytes: &[u8]) -> Option<Packet> {
    let u64_at = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    let size = *bytes.get(4)?;
    let version = u16::from_le_bytes(bytes.get(5..7)?.try_into().ok()?);
    if usize::from(size) != EXTENDED_HEADER
        || version != EXTENDED_VERSION
        || *bytes.get(23)? != EXTENDED_CANARY
    {
        return None;
    }
    let session = i32::from_le_bytes(bytes.get(32..36)?.try_into().ok()?);
    Some(Packet {
        emsg: kind,
        header: Header {
            jobid_target: u64_at(7),
            jobid_source: u64_at(15),
            steamid: u64_at(24),
            client_sessionid: Some(session),
            ..Header::default()
        },
        body: bytes.get(EXTENDED_HEADER..)?.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extended_messages_go_out_and_come_back_with_their_jobs() {
        let packet = extended(855, 9, 76_561_197_960_265_729, 5, &[1, 2, 3]);
        assert_eq!(packet.len(), EXTENDED_HEADER + 3);
        assert_eq!(&packet[..4], &855u32.to_le_bytes());
        // An answer names the job its request came as.
        let mut answer = packet.clone();
        answer[..4].copy_from_slice(&856u32.to_le_bytes());
        answer[7..15].copy_from_slice(&9u64.to_le_bytes());
        answer[15..23].copy_from_slice(&u64::MAX.to_le_bytes());
        let read = unpack(&answer);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].emsg, 856);
        assert_eq!(read[0].header.jobid_target, Some(9));
        assert_eq!(read[0].header.steamid, Some(76_561_197_960_265_729));
        assert_eq!(read[0].body, [1, 2, 3]);
        // Not an extended header: dropped, as before.
        answer[23] = 0;
        assert!(unpack(&answer).is_empty());
    }

    /// Against Steam itself: `cargo test -p cubby-steam -- --ignored`.
    #[test]
    #[ignore = "talks to Steam"]
    fn a_qr_sign_in_begins_on_a_real_server() {
        let connection = Connection::open().unwrap();
        let pending = crate::auth::begin_with_qr(&connection).unwrap();
        let url = pending.challenge_url.clone().unwrap();
        assert!(url.starts_with("https://s.team/q/"), "{url}");
        let mut pending = pending;
        assert_eq!(crate::auth::poll(&connection, &mut pending).unwrap(), None);
        // A password for an account that doesn't exist: refused, as wrong.
        let refused = crate::auth::begin_with_password(
            &connection,
            "cubby-no-such-account-7f3a9c",
            "not the password",
            None,
        )
        .unwrap_err();
        assert!(
            matches!(refused, Error::Refused { result: 5, .. }),
            "{refused:?}"
        );
    }

    fn frame(emsg: u32, header: &Header, body: &[u8]) -> Vec<u8> {
        let header = header.encode_to_vec();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(emsg | PROTO_MASK).to_le_bytes());
        bytes.extend_from_slice(&(header.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&header);
        bytes.extend_from_slice(body);
        bytes
    }

    #[test]
    fn bundled_messages_are_unpacked_in_order() {
        let header = Header {
            jobid_target: Some(7),
            ..Header::default()
        };
        let one = frame(emsg::CLIENT_ACCOUNT_INFO, &header, b"a");
        let two = frame(LOGGED_OFF, &Header::default(), b"bc");
        let mut joined = Vec::new();
        for inner in [&one, &two] {
            joined.extend_from_slice(&(inner.len() as u32).to_le_bytes());
            joined.extend_from_slice(inner);
        }
        let mut gzipped = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzipped.write_all(&joined).unwrap();
        let multi = proto::Multi {
            size_unzipped: Some(joined.len() as u32),
            message_body: Some(gzipped.finish().unwrap()),
        };
        let packets = unpack(&frame(
            emsg::MULTI,
            &Header::default(),
            &multi.encode_to_vec(),
        ));
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].emsg, emsg::CLIENT_ACCOUNT_INFO);
        assert_eq!(packets[0].header.jobid_target, Some(7));
        assert_eq!(packets[1].body, b"bc");
    }
}
