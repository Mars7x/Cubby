//! The connection to `skiffd`.
//!
//! Skaera runs its own executor and Skiff's window links no async runtime, so
//! the socket is plain blocking I/O: one thread reads frames and hands them
//! over through channels, and requests write their frame directly. Replies
//! come back as futures any executor can await
//! (`docs/decisions/0004-daemon-and-ipc.md`).

use skiff_proto::{
    ClientMessage, ErrorKind, Event, FrameDecoder, PROTOCOL_VERSION, Request, RequestId, Response,
    ServerMessage, encode,
};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

type Pending =
    Arc<Mutex<HashMap<RequestId, async_channel::Sender<Result<Response, skiff_proto::Error>>>>>;

/// An open, welcomed connection.
pub(crate) struct Connection {
    writer: Mutex<UnixStream>,
    next_id: AtomicU64,
    pending: Pending,
}

impl Drop for Connection {
    /// Closes the socket both ways, so the reader thread (which holds its
    /// own handle to it) ends, and the daemon lets this connection go.
    fn drop(&mut self) {
        let writer = self
            .writer
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = writer.shutdown(std::net::Shutdown::Both);
    }
}

/// Why a request got no answer.
#[derive(Debug, Clone)]
pub(crate) enum RequestError {
    /// The service answered with an error.
    Refused(skiff_proto::Error),
    /// The connection closed first.
    Disconnected,
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RequestError::Refused(err) => err.fmt(f),
            RequestError::Disconnected => f.write_str("the connection to skiffd closed"),
        }
    }
}

/// What [`Connection::open`] hands back: the connection, the stream of events
/// (closed when the connection is), and the service's version.
pub(crate) struct Opened {
    pub(crate) connection: Arc<Connection>,
    pub(crate) events: async_channel::Receiver<Event>,
    pub(crate) daemon: String,
}

impl Connection {
    /// Connects to the service on `socket`, starting it if it isn't running,
    /// and says Hello. A service from an older Skiff, still running after an
    /// update, makes way for this window's when it's idle. Blocks; call it
    /// off the interface thread.
    pub(crate) fn open(socket: &Path) -> Result<Opened, String> {
        match Connection::hello(socket)? {
            Ok(opened) => Ok(opened),
            Err(refused) if refused.kind == ErrorKind::VersionMismatch => {
                match skiff_proto::read_version_refusal(&refused.message) {
                    Some((theirs, makes_way)) if theirs < PROTOCOL_VERSION => {
                        if !makes_way {
                            return Err("an older skiffd is running a game; close it, \
                                        then open Skiff again"
                                .into());
                        }
                        wait_for_service_to_go(socket)?;
                        Connection::hello(socket)?.map_err(|err| err.message)
                    }
                    Some((theirs, _)) if theirs > PROTOCOL_VERSION => Err(format!(
                        "Skiff's service is newer than this window (protocol {theirs}, \
                         not {PROTOCOL_VERSION}); open the Skiff that came with it"
                    )),
                    _ => Err(refused.message),
                }
            }
            Err(refused) => Err(refused.message),
        }
    }

    /// Connects (starting the service if need be) and says Hello: the
    /// connection, or the service's refusal.
    fn hello(socket: &Path) -> Result<Result<Opened, skiff_proto::Error>, String> {
        let mut stream = connect_or_start(socket)?;
        stream
            .write_all(&encode(&ClientMessage {
                id: RequestId(0),
                request: Request::Hello {
                    protocol: PROTOCOL_VERSION,
                    client: format!("skiff {}", env!("CARGO_PKG_VERSION")),
                },
            }))
            .map_err(|err| format!("couldn't talk to skiffd: {err}"))?;

        let mut decoder = FrameDecoder::new();
        let daemon = match read_message(&mut stream, &mut decoder)? {
            ServerMessage::Reply {
                result: Ok(Response::Welcome { daemon }),
                ..
            } => daemon,
            ServerMessage::Reply {
                result: Err(err), ..
            } => return Ok(Err(err)),
            other => return Err(format!("skiffd answered Hello with {other:?}")),
        };

        let reader = stream
            .try_clone()
            .map_err(|err| format!("couldn't share the socket: {err}"))?;
        let pending = Pending::default();
        let (events_in, events) = async_channel::unbounded();
        let thread_pending = pending.clone();
        std::thread::Builder::new()
            .name("skiffd-reader".into())
            .spawn(move || read_until_closed(reader, decoder, &thread_pending, &events_in))
            .map_err(|err| format!("couldn't start the reader thread: {err}"))?;

        Ok(Ok(Opened {
            connection: Arc::new(Connection {
                writer: Mutex::new(stream),
                next_id: AtomicU64::new(1),
                pending,
            }),
            events,
            daemon,
        }))
    }

    /// Sends `request`; the returned future resolves with the reply.
    ///
    /// The frame is written before this returns. Frames are small and the
    /// service reads continuously, so the write doesn't wait in practice.
    pub(crate) fn request(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<Response, RequestError>> + Send + 'static {
        let id = RequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let (reply_in, reply) = async_channel::bounded(1);
        lock(&self.pending).insert(id, reply_in);
        let written = lock(&self.writer).write_all(&encode(&ClientMessage { id, request }));
        if written.is_err() {
            lock(&self.pending).remove(&id);
        }
        async move {
            written.map_err(|_| RequestError::Disconnected)?;
            match reply.recv().await {
                Ok(Ok(response)) => Ok(response),
                Ok(Err(err)) => Err(RequestError::Refused(err)),
                Err(_) => Err(RequestError::Disconnected),
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Connects to `socket`. If nothing answers, starts the service and waits up
/// to two seconds for it.
fn connect_or_start(socket: &Path) -> Result<UnixStream, String> {
    if let Ok(stream) = UnixStream::connect(socket) {
        return Ok(stream);
    }
    start_service()?;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(stream) = UnixStream::connect(socket) {
            return Ok(stream);
        }
    }
    Err(format!(
        "skiffd didn't start listening on {}",
        socket.display()
    ))
}

/// Starts the service, the `skiffd` beside this program. The sandbox it
/// starts in lives on for as long as the service does, after the window
/// closes (decision 0022).
fn start_service() -> Result<(), String> {
    let beside = std::env::current_exe()
        .map_err(|err| format!("couldn't find skiffd: {err}"))?
        .with_file_name("skiffd");
    let mut daemon = std::process::Command::new(&beside);
    // What the window set for itself (`main.rs`) is its own: the daemon,
    // and games it starts, run as they would have.
    if let Some(set) = std::env::var_os(crate::SET_FOR_SKIFF) {
        for name in set.to_string_lossy().split(',') {
            daemon.env_remove(name);
        }
        daemon.env_remove(crate::SET_FOR_SKIFF);
    }
    let mut daemon = daemon
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        // Its own process group, so a Ctrl+C meant for the window doesn't
        // stop downloads too.
        .process_group(0)
        .spawn()
        .map_err(|err| format!("couldn't start {}: {err}", beside.display()))?;
    // Collected when it exits, so a service that stepped aside (or
    // stopped) doesn't linger as a zombie of the window's while it's open.
    let _ = std::thread::Builder::new()
        .name("skiffd-child".into())
        .spawn(move || daemon.wait());
    Ok(())
}

/// Waits for an older service that said it makes way for this window's to
/// stop listening on `socket`.
pub(crate) fn wait_for_service_to_go(socket: &Path) -> Result<(), String> {
    for _ in 0..100 {
        if UnixStream::connect(socket).is_err() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("the older skiffd said it would stop, but it's still running".into())
}

fn read_message(
    stream: &mut UnixStream,
    decoder: &mut FrameDecoder,
) -> Result<ServerMessage, String> {
    let mut buffer = [0; 4096];
    loop {
        if let Some(message) = decoder.next().map_err(|err| err.to_string())? {
            return Ok(message);
        }
        match stream.read(&mut buffer) {
            Ok(0) => return Err("skiffd closed the connection".into()),
            Ok(read) => decoder.push(&buffer[..read]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(format!("couldn't read from skiffd: {err}")),
        }
    }
}

/// The reader thread: routes replies to their requests and events to the
/// events channel until the connection closes. Closing drops every waiting
/// request's sender, so each resolves as [`RequestError::Disconnected`].
fn read_until_closed(
    mut stream: UnixStream,
    mut decoder: FrameDecoder,
    pending: &Pending,
    events: &async_channel::Sender<Event>,
) {
    while let Ok(message) = read_message(&mut stream, &mut decoder) {
        match message {
            ServerMessage::Reply { id, result } => {
                if let Some(reply) = lock(pending).remove(&id) {
                    let _ = reply.try_send(result);
                }
            }
            ServerMessage::Event(event) => {
                if events.send_blocking(event).is_err() {
                    break;
                }
            }
        }
    }
    lock(pending).clear();
    events.close();
}
