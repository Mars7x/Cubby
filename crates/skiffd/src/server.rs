use crate::Service;
use skiff_proto::{
    ClientMessage, Error, ErrorKind, Event, FrameDecoder, PROTOCOL_VERSION, Request, RequestId,
    Response, ServerMessage, encode,
};
use std::future::Future;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::broadcast::{self, error::RecvError};

/// Listens on `socket`, creating its folder (readable only by this user) if
/// needed.
///
/// A socket file left behind by a service that crashed is replaced. If another
/// service is answering on it, this fails with [`io::ErrorKind::AddrInUse`]
/// instead, so two services never share a library.
pub fn bind(socket: &Path) -> io::Result<UnixListener> {
    let context = |what: &str, err: io::Error| {
        io::Error::new(err.kind(), format!("{what} {}: {err}", socket.display()))
    };
    if let Some(folder) = socket.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)
            .map_err(|err| context("couldn't create the folder for", err))?;
        // Tighten a folder that already existed. This fails if another user
        // owns it, which is what we want.
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
            .map_err(|err| context("couldn't restrict the folder for", err))?;
    }
    match std::os::unix::net::UnixStream::connect(socket) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!(
                    "another skiffd is already listening on {}",
                    socket.display()
                ),
            ));
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        // A socket file nobody is listening on: left by a crashed service.
        Err(err) if err.kind() == io::ErrorKind::ConnectionRefused => std::fs::remove_file(socket)
            .map_err(|err| context("couldn't remove the stale socket", err))?,
        // Anything else (a path too long for a socket, no permission) would
        // fail the same way on bind; report it as it is.
        Err(err) => return Err(context("couldn't use", err)),
    }
    UnixListener::bind(socket).map_err(|err| context("couldn't listen on", err))
}

/// Serves clients on `listener` until `shutdown` completes.
///
/// Each connection runs as its own task, so a slow or stuck client only holds
/// up itself. Connections still open at shutdown are dropped.
pub async fn serve(
    listener: UnixListener,
    service: Arc<Service>,
    shutdown: impl Future<Output = ()>,
) -> io::Result<()> {
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            () = &mut shutdown => return Ok(()),
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                let service = service.clone();
                tokio::spawn(async move {
                    if let Err(err) = connection(stream, service).await {
                        eprintln!("skiffd: dropped a client: {err}");
                    }
                });
            }
        }
    }
}

/// Stops a connection's task for its changes when the connection ends.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What a connection does after answering a request.
enum Then {
    Continue,
    Close,
}

/// How many of one connection's looks are answered at once; the rest wait
/// their turn.
const LOOKS_AT_ONCE: usize = 32;

/// Whether `request` is answered from what the daemon holds and this
/// computer, never asking a service: it skips the queue for those that do.
fn answered_here(request: &Request) -> bool {
    matches!(
        request,
        Request::Library
            | Request::Settings { .. }
            | Request::Jobs
            | Request::Playing
            | Request::InstallOptions { .. }
            | Request::Achievements { .. }
            | Request::CompareAchievements { .. }
            | Request::Profile { .. }
            | Request::Conversations { .. }
            | Request::Messages { .. }
            // Kept between runs: only a game not asked about before asks
            // its service while answering (and saves, after a sync).
            | Request::Compatibility { .. }
            | Request::SaveStatus { .. }
            | Request::AntiCheat { .. }
            | Request::News { .. }
            | Request::Workshop { .. }
            | Request::LocalSaves { .. }
            | Request::Services
            | Request::Account { .. }
            | Request::Preferences
            | Request::Tools
            | Request::ProtonBuilds
            | Request::Runners
    )
}

/// Whether `request` only looks, so it may be answered beside others
/// rather than after them: a game page asks for several such things at
/// once, some from the network (saves, achievements, ratings), and a quick
/// one (its settings) shouldn't wait on a slow one. Anything that changes
/// something is answered in order, one at a time, beside the looks: what a
/// change did reaches the window as its events say, not by asking again.
fn only_looks(request: &Request) -> bool {
    matches!(
        request,
        Request::Library
            | Request::AppGridLauncher { .. }
            | Request::Flatpaks
            | Request::Settings { .. }
            | Request::Jobs
            | Request::Playing
            | Request::Wishlist { .. }
            | Request::Compatibility { .. }
            | Request::InstallOptions { .. }
            | Request::InstallSizes { .. }
            | Request::Branches { .. }
            | Request::SaveStatus { .. }
            | Request::AntiCheat { .. }
            | Request::LocalSaves { .. }
            | Request::Achievements { .. }
            | Request::CompareAchievements { .. }
            | Request::Services
            | Request::Friends { .. }
            | Request::Profile { .. }
            | Request::OwnStatus { .. }
            | Request::Conversations { .. }
            | Request::Messages { .. }
            | Request::Preferences
            | Request::Tools
            | Request::ProtonBuilds
            | Request::Runners
            | Request::Account { .. }
            | Request::GameData { .. }
    )
}

async fn connection(stream: UnixStream, service: Arc<Service>) -> io::Result<()> {
    let (mut reader, mut writer) = stream.into_split();
    let mut decoder = FrameDecoder::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut welcomed = false;
    let mut events: Option<broadcast::Receiver<Event>> = None;
    // Replies to requests answered beside others, as each is ready.
    let (replied, mut replies) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    // How many looks are answered at once.
    let looking = Arc::new(tokio::sync::Semaphore::new(LOOKS_AT_ONCE));
    // Changes, answered one at a time in the order they came, by a task of
    // their own: the connection reads on meanwhile, so a look asked after a
    // slow change (a store's sign-in, a save sync) isn't held up by it.
    let (change, mut changes) = tokio::sync::mpsc::unbounded_channel::<(RequestId, Request)>();
    let in_order = {
        let (service, replied) = (service.clone(), replied.clone());
        tokio::spawn(async move {
            while let Some((id, request)) = changes.recv().await {
                // Changes may write the library to disk; that's kept off the
                // threads that run connections.
                let service = service.clone();
                let result = tokio::task::spawn_blocking(move || service.handle(request))
                    .await
                    .unwrap_or_else(|_| Err(Error::new(ErrorKind::Internal, "the request failed")));
                if replied
                    .send(encode(&ServerMessage::Reply { id, result }))
                    .is_err()
                {
                    return;
                }
            }
        })
    };
    let _stop_with_the_connection = AbortOnDrop(in_order);
    loop {
        tokio::select! {
            Some(reply) = replies.recv() => writer.write_all(&reply).await?,
            read = reader.read(&mut buffer) => {
                let read = read?;
                if read == 0 {
                    return Ok(());
                }
                decoder.push(&buffer[..read]);
                while let Some(ClientMessage { id, request }) = decoder
                    .next::<ClientMessage>()
                    .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?
                {
                    let (result, then) = match request {
                        Request::Hello { protocol, client } if !welcomed => {
                            hello(&service, protocol, &client, &mut welcomed)
                        }
                        _ if !welcomed => (
                            Err(Error::new(ErrorKind::NotWelcomed, "say Hello first")),
                            Then::Close,
                        ),
                        Request::Subscribe => {
                            events.get_or_insert_with(|| service.subscribe());
                            (Ok(Response::Done), Then::Continue)
                        }
                        request if only_looks(&request) => {
                            let (service, replied) = (service.clone(), replied.clone());
                            let looking = looking.clone();
                            tokio::spawn(async move {
                                // Those that may ask a service, a few at a
                                // time: stuck on a slow one, they can't take
                                // every thread there is. What's answered
                                // here and now never waits behind them.
                                let _turn = if answered_here(&request) {
                                    None
                                } else {
                                    looking.acquire_owned().await.ok()
                                };
                                let result =
                                    tokio::task::spawn_blocking(move || service.handle(request))
                                        .await
                                        .unwrap_or_else(|_| {
                                            Err(Error::new(ErrorKind::Internal, "the request failed"))
                                        });
                                let _ = replied.send(encode(&ServerMessage::Reply { id, result }));
                            });
                            continue;
                        }
                        request => {
                            let _ = change.send((id, request));
                            continue;
                        }
                    };
                    writer.write_all(&encode(&ServerMessage::Reply { id, result })).await?;
                    if let Then::Close = then {
                        return Ok(());
                    }
                }
            }
            event = next_event(&mut events) => match event {
                Ok(event) => writer.write_all(&encode(&ServerMessage::Event(event))).await?,
                Err(RecvError::Lagged(missed)) => {
                    // The client's copy of the library is now wrong. Closing
                    // makes it reconnect and load it again.
                    return Err(io::Error::other(format!("fell {missed} events behind")));
                }
                Err(RecvError::Closed) => return Ok(()),
            },
        }
    }
}

fn hello(
    service: &Service,
    protocol: u32,
    client: &str,
    welcomed: &mut bool,
) -> (Result<Response, Error>, Then) {
    if protocol != PROTOCOL_VERSION {
        let makes_way = protocol > PROTOCOL_VERSION && service.step_aside();
        let message = skiff_proto::version_refusal(client, protocol, makes_way);
        return (
            Err(Error::new(ErrorKind::VersionMismatch, message)),
            Then::Close,
        );
    }
    *welcomed = true;
    let daemon = format!("skiffd {}", env!("CARGO_PKG_VERSION"));
    (Ok(Response::Welcome { daemon }), Then::Continue)
}

/// The next event for a subscribed connection; never ready for one that
/// hasn't subscribed.
async fn next_event(events: &mut Option<broadcast::Receiver<Event>>) -> Result<Event, RecvError> {
    match events {
        Some(events) => events.recv().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_go_beside_others_and_changes_stay_in_order() {
        let game: skiff_core::GameId = "epic:test".parse().unwrap();
        assert!(only_looks(&Request::Settings(game.clone())));
        assert!(only_looks(&Request::SaveStatus(game.clone())));
        assert!(only_looks(&Request::Compatibility(game.clone())));
        assert!(!only_looks(&Request::SyncSaves(game.clone())));
        assert!(!only_looks(&Request::Launch(game.clone())));
        assert!(!only_looks(&Request::Uninstall {
            game,
            with_data: false
        }));
        assert!(!only_looks(&Request::Refresh));
    }
}
