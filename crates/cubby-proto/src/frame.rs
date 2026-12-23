use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt;

/// The largest frame either side accepts, in bytes. A full library of a few
/// thousand games fits with room to spare; anything bigger is a fault or a
/// hostile peer, and the connection is dropped.
pub const MAX_FRAME_LEN: usize = 16 * 1024 * 1024;

const HEADER_LEN: usize = 4;

/// `message` as one frame: its encoded length as four little-endian bytes,
/// then the encoded message.
///
/// # Panics
///
/// If the message encodes to more than [`MAX_FRAME_LEN`] bytes, which only a
/// bug can cause (a frame that big would be refused by the peer anyway).
pub fn encode<T: Serialize>(message: &T) -> Vec<u8> {
    let mut frame = postcard::to_extend(message, vec![0; HEADER_LEN])
        .unwrap_or_else(|err| panic!("protocol messages always encode: {err}"));
    let len = frame.len() - HEADER_LEN;
    assert!(
        len <= MAX_FRAME_LEN,
        "frame of {len} bytes exceeds the limit"
    );
    frame[..HEADER_LEN].copy_from_slice(&(len as u32).to_le_bytes());
    frame
}

/// Reassembles frames from bytes as they arrive.
///
/// Feed it whatever the socket produced with [`FrameDecoder::push`], then call
/// [`FrameDecoder::next`] until it returns `Ok(None)`. Bytes may arrive split
/// anywhere, including inside a frame's header.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
}

impl FrameDecoder {
    /// A decoder with nothing buffered.
    pub fn new() -> FrameDecoder {
        FrameDecoder::default()
    }

    /// Adds bytes read from the peer.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next whole message, `Ok(None)` if more bytes are needed, or an
    /// error after which the connection should be closed.
    #[allow(clippy::should_implement_trait)] // Fallible and generic; not an Iterator.
    pub fn next<T: DeserializeOwned>(&mut self) -> Result<Option<T>, DecodeError> {
        let Some(header) = self.buffer.first_chunk::<HEADER_LEN>() else {
            return Ok(None);
        };
        let len = u32::from_le_bytes(*header) as usize;
        if len > MAX_FRAME_LEN {
            return Err(DecodeError::TooLarge(len));
        }
        let end = HEADER_LEN + len;
        if self.buffer.len() < end {
            return Ok(None);
        }
        let message = postcard::from_bytes(&self.buffer[HEADER_LEN..end])
            .map_err(|err| DecodeError::Malformed(err.to_string()));
        self.buffer.drain(..end);
        message.map(Some)
    }
}

/// Bytes that aren't a valid frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The header announced a frame over [`MAX_FRAME_LEN`].
    TooLarge(usize),
    /// The frame's contents aren't a message of the expected type, usually
    /// because the peer speaks another protocol version.
    Malformed(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::TooLarge(len) => write!(f, "frame of {len} bytes is over the limit"),
            DecodeError::Malformed(err) => write!(f, "malformed message: {err}"),
        }
    }
}

impl std::error::Error for DecodeError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClientMessage, PROTOCOL_VERSION, Request, RequestId};

    fn hello() -> ClientMessage {
        ClientMessage {
            id: RequestId(7),
            request: Request::Hello {
                protocol: PROTOCOL_VERSION,
                client: "test".into(),
            },
        }
    }

    #[test]
    fn round_trips_a_byte_at_a_time() {
        let bytes = [encode(&hello()), encode(&hello())].concat();
        let mut decoder = FrameDecoder::new();
        let mut decoded = Vec::new();
        for byte in bytes {
            decoder.push(&[byte]);
            while let Some(message) = decoder.next::<ClientMessage>().unwrap() {
                decoded.push(message);
            }
        }
        assert_eq!(decoded, [hello(), hello()]);
    }

    #[test]
    fn carries_core_types_intact() {
        use crate::{Event, ServerMessage};
        use cubby_core::{Game, GameId, InstallState, Playtime, Source, UnixTime};
        use std::time::Duration;

        let game = Game {
            id: GameId::new(Source::Epic, "Saltwind").unwrap(),
            title: "Saltwind".into(),
            platforms: vec![cubby_core::Platform::Windows],
            art: Default::default(),
            install: InstallState::NotInstalled,
            playtime: Playtime {
                total: Duration::from_secs(41 * 3600),
                last_played: Some(UnixTime(1_795_900_000)),
            },
            favourite: true,
            description: None,
            store_page: None,
            extras: Default::default(),
            app_grid: Default::default(),
        };
        let message = ServerMessage::Event(Event::GameChanged(Box::new(game)));
        let mut decoder = FrameDecoder::new();
        decoder.push(&encode(&message));
        assert_eq!(decoder.next::<ServerMessage>().unwrap(), Some(message));
    }

    #[test]
    fn refuses_oversized_frames_before_buffering_them() {
        let mut decoder = FrameDecoder::new();
        decoder.push(&(MAX_FRAME_LEN as u32 + 1).to_le_bytes());
        assert_eq!(
            decoder.next::<ClientMessage>(),
            Err(DecodeError::TooLarge(MAX_FRAME_LEN + 1))
        );
    }

    #[test]
    fn reports_malformed_contents() {
        let mut decoder = FrameDecoder::new();
        decoder.push(&[1, 0, 0, 0, 0xff]);
        assert!(matches!(
            decoder.next::<ClientMessage>(),
            Err(DecodeError::Malformed(_))
        ));
    }
}
