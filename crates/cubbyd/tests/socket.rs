//! Runs a real service on a temporary socket and talks to it as a client
//! would.

// Test helpers outside `#[test]` functions; a panic is the right failure here.
#![allow(clippy::unwrap_used)]

use cubby_core::{GameId, Platform};
use cubby_proto::{
    ClientMessage, ErrorKind, Event, FrameDecoder, PROTOCOL_VERSION, Request, RequestId, Response,
    ServerMessage, encode,
};
use cubbyd::{Jobs, Library, Service, StoredPreferences};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::oneshot;

struct Running {
    socket: PathBuf,
    stop: Option<oneshot::Sender<()>>,
    _folder: tempfile::TempDir,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

fn start() -> Running {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("run/cubbyd.sock");
    let listener = cubbyd::bind(&socket).unwrap();
    let (stop, stopped) = oneshot::channel();
    let service = Arc::new(Service::new(
        Library::in_memory(),
        Jobs::in_memory(),
        StoredPreferences::in_memory(),
    ));
    tokio::spawn(cubbyd::serve(listener, service, async {
        let _ = stopped.await;
    }));
    Running {
        socket,
        stop: Some(stop),
        _folder: folder,
    }
}

struct Client {
    stream: UnixStream,
    decoder: FrameDecoder,
    next_id: u64,
}

impl Client {
    async fn connect(running: &Running) -> Client {
        Client {
            stream: UnixStream::connect(&running.socket).await.unwrap(),
            decoder: FrameDecoder::new(),
            next_id: 0,
        }
    }

    async fn welcomed(running: &Running) -> Client {
        let mut client = Client::connect(running).await;
        let reply = client.request(hello(PROTOCOL_VERSION)).await;
        assert!(matches!(reply, Ok(Response::Welcome { .. })), "{reply:?}");
        client
    }

    async fn send(&mut self, request: Request) -> RequestId {
        self.next_id += 1;
        let id = RequestId(self.next_id);
        let frame = encode(&ClientMessage { id, request });
        self.stream.write_all(&frame).await.unwrap();
        id
    }

    /// The next message, or `None` once the service hangs up.
    async fn receive(&mut self) -> Option<ServerMessage> {
        let mut buffer = [0; 4096];
        loop {
            if let Some(message) = self.decoder.next().unwrap() {
                return Some(message);
            }
            match self.stream.read(&mut buffer).await.unwrap() {
                0 => return None,
                read => self.decoder.push(&buffer[..read]),
            }
        }
    }

    async fn request(&mut self, request: Request) -> Result<Response, cubby_proto::Error> {
        let id = self.send(request).await;
        loop {
            match self.receive().await {
                Some(ServerMessage::Reply {
                    id: replied,
                    result,
                }) if replied == id => {
                    return result;
                }
                Some(_) => continue,
                None => panic!("the service hung up"),
            }
        }
    }

    async fn event(&mut self) -> Event {
        loop {
            match self.receive().await {
                Some(ServerMessage::Event(event)) => return event,
                Some(_) => continue,
                None => panic!("the service hung up"),
            }
        }
    }
}

fn hello(protocol: u32) -> Request {
    Request::Hello {
        protocol,
        client: "socket test".into(),
    }
}

fn import(title: &str) -> Request {
    Request::Import {
        title: title.into(),
        executable: "/games/saltwind/run".into(),
        platform: Platform::Linux,
    }
}

#[tokio::test]
async fn refuses_requests_before_hello() {
    let running = start();
    let mut client = Client::connect(&running).await;
    let err = client.request(Request::Library).await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::NotWelcomed);
    assert!(
        client.receive().await.is_none(),
        "the connection stays open"
    );
}

#[tokio::test]
async fn refuses_another_protocol_version() {
    let running = start();
    let mut client = Client::connect(&running).await;
    let err = client
        .request(hello(PROTOCOL_VERSION + 1))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::VersionMismatch);
    assert!(
        client.receive().await.is_none(),
        "the connection stays open"
    );
}

#[tokio::test]
async fn subscribers_see_other_clients_changes() {
    let running = start();
    let mut watcher = Client::welcomed(&running).await;
    assert_eq!(
        watcher.request(Request::Subscribe).await,
        Ok(Response::Done)
    );

    let mut editor = Client::welcomed(&running).await;
    let id = match editor.request(import("Saltwind")).await {
        Ok(Response::Imported(id)) => id,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        id,
        GameId::new(cubby_core::Source::Imported, "saltwind").unwrap()
    );

    match watcher.event().await {
        Event::GameChanged(game) => assert_eq!(game.id, id),
        other => panic!("{other:?}"),
    }
    match editor.request(Request::Library).await {
        Ok(Response::Library(games)) => assert_eq!(games.len(), 1),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_game_that_isnt_there_cant_start() {
    let running = start();
    let mut client = Client::welcomed(&running).await;
    let game = GameId::new(cubby_core::Source::Epic, "x").unwrap();
    let err = client.request(Request::Launch(game)).await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::UnknownGame);
}

#[tokio::test]
async fn a_second_service_refuses_a_live_socket() {
    let running = start();
    let err = cubbyd::bind(&running.socket).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
}

#[tokio::test]
async fn replaces_a_stale_socket() {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("cubbyd.sock");
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    assert!(socket.exists(), "a socket file is left behind");
    cubbyd::bind(&socket).unwrap();
}
