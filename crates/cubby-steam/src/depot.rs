//! A depot's files and chunks, from Steam's content servers (its CDN):
//!
//! - **Keys:** each depot's AES key, which Steam gives only to an account
//!   that owns it (`ClientGetDepotDecryptionKey`); and for each manifest a
//!   request code good for a few minutes
//!   (`ContentServerDirectory.GetManifestRequestCode`).
//! - **The manifest:** `depot/DEPOT/manifest/GID/5/CODE`, a ZIP of one file
//!   in sections (`u32` magic, `u32` length, protobuf): the files, each a
//!   list of chunks at offsets, their names encrypted with the depot key.
//! - **Chunks:** `depot/DEPOT/chunk/SHA1`, each AES-256 (its IV encrypted
//!   with ECB in the first 16 bytes, then CBC) and compressed, in Valve's
//!   Zstd (`VSZa`) or LZMA (`VZa`) frame, or a ZIP. Checked by SHA-1, length and an
//!   Adler-32 started at 0, not 1, as Steam's is.
//!
//! The formats are as SteamKit2 and DepotDownloader read them.

use crate::proto::{self, emsg};
use crate::session::Session;
use crate::{Error, Result};
use aes::cipher::{BlockDecrypt, BlockDecryptMut, KeyInit, KeyIvInit, block_padding::Pkcs7};
use prost::Message as _;
use serde::{Deserialize, Serialize};
use sha1::Digest as _;
use std::io::Read;
use std::time::Duration;

/// A depot's 32-byte AES key.
pub type DepotKey = [u8; 32];

const PAYLOAD_MAGIC: u32 = 0x71F6_17D0;
const METADATA_MAGIC: u32 = 0x1F48_12BE;
const SIGNATURE_MAGIC: u32 = 0x1B81_B817;
const END_MAGIC: u32 = 0x32C4_15AB;

/// Depot file flags (`EDepotFileFlag`).
const FLAG_EXECUTABLE: u32 = 32;
const FLAG_DIRECTORY: u32 = 64;
const FLAG_SYMLINK: u32 = 512;

/// How long one chunk's request may take.
const CHUNK_WITHIN: Duration = Duration::from_secs(15);

/// One of Steam's content servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Its host name.
    pub host: String,
    /// Whether to fetch over HTTPS.
    pub https: bool,
    /// Whether it takes plain HTTP too (it doesn't insist on HTTPS).
    pub http: bool,
}

impl Server {
    fn url(&self, path: &str) -> Result<String> {
        if !self.https {
            return Err(Error::Protocol("The content server needs HTTPS".into()));
        }
        Ok(format!("https://{}/{path}", self.host))
    }
}

/// One file in a depot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Its path in the install folder, `/` between folders.
    pub path: String,
    /// Its size.
    pub size: u64,
    /// Steam's flags for it.
    pub flags: u32,
    /// SHA-1 of its contents.
    pub sha1: [u8; 20],
    /// Its chunks, by offset.
    pub chunks: Vec<Chunk>,
    /// Where a link points, for a symbolic link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl File {
    /// A folder, rather than a file.
    pub fn is_folder(&self) -> bool {
        self.flags & FLAG_DIRECTORY != 0
    }
    /// A program, to make runnable.
    pub fn is_executable(&self) -> bool {
        self.flags & FLAG_EXECUTABLE != 0
    }
    /// A symbolic link.
    pub fn is_link(&self) -> bool {
        self.flags & FLAG_SYMLINK != 0
    }

    /// One of Steam's install scripts (`installscript.vdf`): what to run
    /// in the game's Windows environment before it first starts.
    pub fn is_install_script(&self) -> bool {
        self.flags & 256 != 0
    }
}

/// One chunk of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chunk {
    /// Its id: SHA-1 of its data.
    pub sha: [u8; 20],
    /// Adler-32 (started at 0) of its data.
    pub adler: u32,
    /// Where it goes in its file.
    pub offset: u64,
    /// Its data's size.
    pub size: u32,
    /// What fetching it downloads.
    pub compressed: u32,
}

impl Chunk {
    /// Its id as the CDN names it.
    pub fn id(&self) -> String {
        hex(&self.sha)
    }
}

/// A depot's manifest: its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The depot.
    pub depot: u32,
    /// The manifest's id.
    pub gid: u64,
    /// Its files, folders and links.
    pub files: Vec<File>,
}

/// The depot's key, if the account owns the depot.
pub fn depot_key(session: &Session, app: u32, depot: u32) -> Result<DepotKey> {
    let answers: Vec<proto::GetDepotDecryptionKeyResponse> = session.connection.request(
        emsg::CLIENT_GET_DEPOT_DECRYPTION_KEY,
        &proto::GetDepotDecryptionKey {
            depot_id: Some(depot),
            app_id: Some(app),
        },
        |_| false,
    )?;
    let answer = answers
        .into_iter()
        .next()
        .ok_or_else(|| Error::Protocol("no answer for the depot key".into()))?;
    match answer.eresult.unwrap_or(2) {
        1 => answer
            .depot_encryption_key
            .and_then(|key| key.try_into().ok())
            .ok_or_else(|| Error::Protocol("the depot key isn’t 32 bytes".into())),
        result => Err(Error::Refused {
            result,
            message: format!("no key for depot {depot}"),
        }),
    }
}

/// Steam's content servers for this computer, best first.
pub fn servers(session: &Session, app: u32) -> Result<Vec<Server>> {
    let answer: proto::GetServersForSteamPipeResponse = session.connection.call(
        "ContentServerDirectory.GetServersForSteamPipe#1",
        &proto::GetServersForSteamPipeRequest {
            // Those near this computer, as Steam placed it at signing on.
            cell_id: Some(session.cell),
            max_servers: Some(20),
        },
        true,
    )?;
    let mut servers: Vec<(f32, Server)> = answer
        .servers
        .into_iter()
        .filter(|server| matches!(server.r#type.as_deref(), Some("CDN" | "SteamCache")))
        .filter(|server| server.https_support.as_deref() != Some("none"))
        .filter(|server| !server.steam_china_only.unwrap_or(false))
        .filter(|server| !server.use_as_proxy.unwrap_or(false))
        .filter(|server| server.allowed_app_ids.is_empty() || server.allowed_app_ids.contains(&app))
        .filter_map(|server| {
            let host = server.vhost.clone().or(server.host.clone())?;
            Some((
                server.weighted_load.unwrap_or(0.),
                Server {
                    host,
                    https: server.https_support.as_deref() != Some("none"),
                    http: server.https_support.as_deref() != Some("mandatory"),
                },
            ))
        })
        .collect();
    servers.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(servers.into_iter().map(|(_, server)| server).collect())
}

/// The code a manifest's download needs, good for a few minutes.
pub fn request_code(
    session: &Session,
    app: u32,
    depot: u32,
    manifest: u64,
    branch: &str,
) -> Result<u64> {
    let answer: proto::GetManifestRequestCodeResponse = session.connection.call(
        "ContentServerDirectory.GetManifestRequestCode#1",
        &proto::GetManifestRequestCodeRequest {
            app_id: Some(app),
            depot_id: Some(depot),
            manifest_id: Some(manifest),
            app_branch: Some(branch.to_owned()),
        },
        true,
    )?;
    match answer.manifest_request_code {
        Some(code) if code != 0 => Ok(code),
        _ => Err(Error::Refused {
            result: 15,
            message: format!("Steam gave no code for depot {depot}’s files"),
        }),
    }
}

/// A token some content servers ask for (`?token`), for `depot` on
/// `server`.
pub fn cdn_token(session: &Session, app: u32, depot: u32, server: &Server) -> Result<String> {
    let answer: proto::GetCdnAuthTokenResponse = session.connection.call(
        "ContentServerDirectory.GetCDNAuthToken#1",
        &proto::GetCdnAuthTokenRequest {
            depot_id: Some(depot),
            host_name: Some(server.host.clone()),
            app_id: Some(app),
        },
        true,
    )?;
    Ok(answer.token.unwrap_or_default())
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
    get_within(url, limit, None)
}

/// As [`get`], given up on after `within` rather than the agent's usual
/// time.
fn get_within(url: &str, limit: u64, within: Option<Duration>) -> Result<Vec<u8>> {
    let mut request = crate::http::agent()
        .get(url)
        .header("User-Agent", "Valve/Steam HTTP Client 1.0");
    if let Some(within) = within {
        request = request.config().timeout_global(Some(within)).build();
    }
    let mut reply = request.call().map_err(crate::http::error)?;
    reply
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|err| Error::Network(err.to_string()))
}

/// Downloads and reads a depot's manifest.
pub fn manifest(
    server: &Server,
    depot: u32,
    gid: u64,
    code: u64,
    key: &DepotKey,
) -> Result<Manifest> {
    let zipped = get(
        &server.url(&format!("depot/{depot}/manifest/{gid}/5/{code}"))?,
        512 * 1024 * 1024,
    )?;
    let bytes = unzip(&zipped)?;
    let manifest = read_manifest(&bytes, Some(key))?;
    if manifest.depot != depot || manifest.gid != gid {
        return Err(Error::Protocol("The server sent another manifest".into()));
    }
    Ok(manifest)
}

/// A manifest's sections, read.
fn read_manifest(bytes: &[u8], key: Option<&DepotKey>) -> Result<Manifest> {
    let odd = |why: &str| Error::Protocol(format!("odd manifest: {why}"));
    let mut payload = None;
    let mut metadata = None;
    let mut at = 0;
    loop {
        let word = |at: usize| -> Result<u32> {
            Ok(u32::from_le_bytes(
                bytes
                    .get(at..at + 4)
                    .ok_or_else(|| odd("it ends early"))?
                    .try_into()
                    .map_err(|_| odd("it ends early"))?,
            ))
        };
        let magic = word(at)?;
        if magic == END_MAGIC {
            break;
        }
        let length = word(at + 4)? as usize;
        let section = bytes
            .get(at + 8..at + 8 + length)
            .ok_or_else(|| odd("a section runs past its end"))?;
        match magic {
            PAYLOAD_MAGIC => {
                payload = Some(
                    proto::ManifestPayload::decode(section)
                        .map_err(|err| Error::Protocol(err.to_string()))?,
                )
            }
            METADATA_MAGIC => {
                metadata = Some(
                    proto::ManifestMetadata::decode(section)
                        .map_err(|err| Error::Protocol(err.to_string()))?,
                )
            }
            SIGNATURE_MAGIC => {}
            _ => return Err(odd("an unknown section")),
        }
        at += 8 + length;
    }
    let payload = payload.ok_or_else(|| odd("no files"))?;
    let metadata = metadata.ok_or_else(|| odd("no details"))?;
    let encrypted = metadata.filenames_encrypted.unwrap_or(false);
    let name = |text: &str| -> Result<String> {
        let plain = if encrypted {
            let key = key.ok_or_else(|| odd("its names need the depot key"))?;
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD
                // Wrapped in lines, as MIME's base64 is.
                .decode(text.split_whitespace().collect::<String>())
                .map_err(|err| Error::Protocol(err.to_string()))?;
            let plain = decrypt(&bytes, key)?;
            String::from_utf8_lossy(&plain).into_owned()
        } else {
            text.to_owned()
        };
        Ok(plain.trim_end_matches('\0').replace('\\', "/"))
    };
    let mut files = Vec::with_capacity(payload.mappings.len());
    for mapping in payload.mappings {
        let mut chunks: Vec<Chunk> = mapping
            .chunks
            .iter()
            .filter_map(|chunk| {
                Some(Chunk {
                    sha: chunk.sha.clone()?.try_into().ok()?,
                    adler: chunk.crc.unwrap_or(0),
                    offset: chunk.offset.unwrap_or(0),
                    size: chunk.cb_original.unwrap_or(0),
                    compressed: chunk.cb_compressed.unwrap_or(0),
                })
            })
            .collect();
        chunks.sort_by_key(|chunk| chunk.offset);
        let size = mapping.size.unwrap_or(0);
        let sha1 = match mapping.sha_content.and_then(|sha| sha.try_into().ok()) {
            // An empty file's hash is the empty hash, whatever Steam wrote.
            Some(_) | None if size == 0 => EMPTY_SHA1,
            Some(sha) => sha,
            None => return Err(odd("a file has no hash")),
        };
        files.push(File {
            path: name(mapping.filename.as_deref().unwrap_or_default())?,
            size,
            flags: mapping.flags.unwrap_or(0),
            sha1,
            chunks,
            link: match mapping.linktarget.filter(|link| !link.is_empty()) {
                Some(link) => Some(name(&link)?),
                None => None,
            },
        });
    }
    // As Steam sorts them.
    files.sort_by_key(|file| file.path.to_lowercase());
    Ok(Manifest {
        depot: metadata.depot_id.unwrap_or(0),
        gid: metadata.gid_manifest.unwrap_or(0),
        files,
    })
}

/// SHA-1 of nothing.
const EMPTY_SHA1: [u8; 20] = [
    0xda, 0x39, 0xa3, 0xee, 0x5e, 0x6b, 0x4b, 0x0d, 0x32, 0x55, 0xbf, 0xef, 0x95, 0x60, 0x18, 0x90,
    0xaf, 0xd8, 0x07, 0x09,
];

/// Downloads one chunk and gives its data, checked. `token`: the server's
/// CDN token, if it asked for one.
pub fn chunk(
    server: &Server,
    depot: u32,
    chunk: &Chunk,
    key: &DepotKey,
    token: Option<&str>,
) -> Result<Vec<u8>> {
    let mut url = server.url(&format!("depot/{depot}/chunk/{}", chunk.id()))?;
    // Steam's tokens come as a query already (`?token=…`).
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        if !token.starts_with('?') {
            url.push_str("?token=");
        }
        url.push_str(token);
    }
    // A megabyte or so: one this slow is stuck, and is asked for again
    // elsewhere.
    let fetched = get_within(
        &url,
        u64::from(chunk.compressed) + 1024 * 1024,
        Some(CHUNK_WITHIN),
    )?;
    decode_chunk(&fetched, chunk, key)
}

/// A chunk's data from what the CDN sent.
pub fn decode_chunk(fetched: &[u8], chunk: &Chunk, key: &DepotKey) -> Result<Vec<u8>> {
    if chunk.size == 0 || chunk.size > 64 << 20 {
        return Err(Error::Protocol("Invalid Steam chunk size".into()));
    }
    let plain = decrypt(fetched, key)?;
    let data = decompress(&plain, chunk.size as usize)?;
    if data.len() != chunk.size as usize {
        return Err(Error::Protocol(format!(
            "chunk {} came out {} bytes, not {}",
            chunk.id(),
            data.len(),
            chunk.size
        )));
    }
    if adler32(&data) != chunk.adler || sha1::Sha1::digest(&data)[..] != chunk.sha {
        return Err(Error::Protocol(format!(
            "chunk {} doesn’t match its checksum (the wrong depot key?)",
            chunk.id()
        )));
    }
    Ok(data)
}

/// AES-256: the first block is the IV, encrypted with ECB; the rest is CBC
/// with PKCS#7 padding.
fn decrypt(bytes: &[u8], key: &DepotKey) -> Result<Vec<u8>> {
    if bytes.len() < 32 || !bytes.len().is_multiple_of(16) {
        return Err(Error::Protocol("encrypted data of an odd size".into()));
    }
    let cipher = aes::Aes256::new(key.into());
    let mut iv = aes::Block::clone_from_slice(&bytes[..16]);
    cipher.decrypt_block(&mut iv);
    cbc::Decryptor::<aes::Aes256>::new(key.into(), &iv)
        .decrypt_padded_vec_mut::<Pkcs7>(&bytes[16..])
        .map_err(|_| Error::Protocol("couldn’t decrypt (the wrong depot key?)".into()))
}

/// Data in one of Valve's frames, or a ZIP.
fn decompress(bytes: &[u8], size: usize) -> Result<Vec<u8>> {
    let odd = |why: &str| Error::Protocol(format!("a chunk’s {why}"));
    // Packages don't have an expected size. Chunks do.
    let limit = if size == 0 { 512 << 20 } else { size };
    if bytes.starts_with(b"VSZa") {
        // 8 bytes of header (magic, CRC), 15 of footer.
        let frame = bytes
            .get(8..bytes.len().saturating_sub(15))
            .ok_or_else(|| odd("Zstd frame is short"))?;
        let mut out = Vec::new();
        ruzstd::decoding::StreamingDecoder::new(frame)
            .map_err(|err| odd(&err.to_string()))?
            .take(limit as u64 + 1)
            .read_to_end(&mut out)
            .map_err(|err| odd(&err.to_string()))?;
        if out.len() > limit {
            return Err(odd("Zstd frame is too large"));
        }
        return Ok(out);
    }
    if bytes.starts_with(b"VZa") {
        // 7 bytes of header ("VZ", 'a', CRC or time), 5 of LZMA properties,
        // the stream, then 10 of footer (CRC, size, "zv").
        if bytes.len() < 7 + 5 + 10 || !bytes.ends_with(b"zv") {
            return Err(odd("LZMA frame is short"));
        }
        let footer = &bytes[bytes.len() - 10..];
        let unpacked = u32::from_le_bytes([footer[4], footer[5], footer[6], footer[7]]);
        if unpacked as usize > limit || (size != 0 && unpacked as usize != size) {
            return Err(odd("LZMA size is wrong"));
        }
        // As an .lzma file: properties, size, stream.
        let mut lzma = Vec::with_capacity(bytes.len() + 8);
        lzma.extend_from_slice(&bytes[7..12]);
        lzma.extend_from_slice(&u64::from(unpacked).to_le_bytes());
        lzma.extend_from_slice(&bytes[12..bytes.len() - 10]);
        let mut out = Vec::new();
        lzma_rs::lzma_decompress(&mut std::io::BufReader::new(lzma.as_slice()), &mut out)
            .map_err(|err| odd(&err.to_string()))?;
        return Ok(out);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return unzip_with_limit(bytes, limit);
    }
    Err(odd("compression is unknown"))
}

/// One of the Steam client's own packages: a ZIP, in Valve's LZMA frame or
/// as it is.
pub(crate) fn decompress_package(bytes: Vec<u8>) -> Result<Vec<u8>> {
    if bytes.starts_with(b"PK\x03\x04") {
        return Ok(bytes);
    }
    decompress(&bytes, 0)
}

/// The one file in a ZIP, found by its central directory.
pub(crate) fn unzip_one(bytes: &[u8]) -> Result<Vec<u8>> {
    unzip(bytes)
}

/// The one file in a ZIP, found by its central directory.
fn unzip(bytes: &[u8]) -> Result<Vec<u8>> {
    unzip_with_limit(bytes, 512 << 20)
}

fn unzip_with_limit(bytes: &[u8], limit: usize) -> Result<Vec<u8>> {
    let odd = |why: &str| Error::Protocol(format!("a ZIP {why}"));
    let u16_at = |at: usize| -> Result<usize> {
        let b = bytes.get(at..at + 2).ok_or_else(|| odd("ends early"))?;
        Ok(u16::from_le_bytes([b[0], b[1]]) as usize)
    };
    let u32_at = |at: usize| -> Result<usize> {
        let b = bytes.get(at..at + 4).ok_or_else(|| odd("ends early"))?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    // The end record, within the last 64 KB (its comment can be that long).
    let start = bytes.len().saturating_sub(22 + 65_535);
    let end = (start..=bytes.len().saturating_sub(22))
        .rev()
        .find(|&at| bytes[at..].starts_with(&[0x50, 0x4b, 0x05, 0x06]))
        .ok_or_else(|| odd("has no directory"))?;
    let central = u32_at(end + 16)?;
    if u32_at(central)? != 0x0201_4b50 {
        return Err(odd("directory is damaged"));
    }
    let method = u16_at(central + 10)?;
    let compressed = u32_at(central + 20)?;
    let size = u32_at(central + 24)?;
    if size > limit {
        return Err(odd("entry is too large"));
    }
    let local = u32_at(central + 42)?;
    if u32_at(local)? != 0x0403_4b50 {
        return Err(odd("entry is damaged"));
    }
    let data_at = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
    let data = bytes
        .get(data_at..data_at + compressed)
        .ok_or_else(|| odd("entry runs past its end"))?;
    match method {
        0 if data.len() == size => Ok(data.to_vec()),
        8 => {
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(data)
                .take(size as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|err| odd(&err.to_string()))?;
            if out.len() != size {
                return Err(odd("entry has the wrong size"));
            }
            Ok(out)
        }
        _ => Err(odd("uses an unknown compression")),
    }
}

/// Adler-32 started at 0, as Steam checks chunks (not 1, as zlib starts).
pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let (mut a, mut b) = (0u32, 0u32);
    for block in data.chunks(5552) {
        for byte in block {
            a += u32::from(*byte);
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    (b << 16) | a
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{BlockEncrypt, BlockEncryptMut};
    use std::io::Write;

    const KEY: DepotKey = [7; 32];

    /// Encrypts as Steam does: a random IV, ECB-encrypted first, then CBC.
    fn encrypt(plain: &[u8]) -> Vec<u8> {
        let iv = aes::Block::clone_from_slice(&[3; 16]);
        let mut first = iv;
        aes::Aes256::new((&KEY).into()).encrypt_block(&mut first);
        let rest = cbc::Encryptor::<aes::Aes256>::new((&KEY).into(), &iv)
            .encrypt_padded_vec_mut::<Pkcs7>(plain);
        [first.to_vec(), rest].concat()
    }

    fn zip_of(data: &[u8]) -> Vec<u8> {
        let mut deflated =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        deflated.write_all(data).unwrap();
        let deflated = deflated.finish().unwrap();
        let mut zip = Vec::new();
        let local = zip.len() as u32;
        zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        zip.extend_from_slice(&[0; 22]);
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.push(b'z');
        zip.extend_from_slice(&deflated);
        let central = zip.len() as u32;
        let mut entry = vec![0u8; 46];
        entry[..4].copy_from_slice(&0x0201_4b50u32.to_le_bytes());
        entry[10..12].copy_from_slice(&8u16.to_le_bytes());
        entry[20..24].copy_from_slice(&(deflated.len() as u32).to_le_bytes());
        entry[24..28].copy_from_slice(&(data.len() as u32).to_le_bytes());
        entry[28..30].copy_from_slice(&1u16.to_le_bytes());
        entry[42..46].copy_from_slice(&local.to_le_bytes());
        zip.extend_from_slice(&entry);
        zip.push(b'z');
        let mut end = vec![0u8; 22];
        end[..4].copy_from_slice(&0x0605_4b50u32.to_le_bytes());
        end[16..20].copy_from_slice(&central.to_le_bytes());
        zip.extend_from_slice(&end);
        zip
    }

    #[test]
    fn steams_adler_starts_at_zero() {
        // zlib's (started at 1) of "Wikipedia" is 0x11E60398.
        assert_ne!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b""), 0);
        assert_eq!(adler32(b"a"), (97 << 16) | 97);
    }

    #[test]
    fn a_zipped_encrypted_chunk_is_read_and_checked() {
        let data = b"the data of a chunk, a few times over ".repeat(40);
        let chunk = Chunk {
            sha: sha1::Sha1::digest(&data).into(),
            adler: adler32(&data),
            offset: 0,
            size: data.len() as u32,
            compressed: 0,
        };
        assert!(unzip_with_limit(&zip_of(&data), data.len() - 1).is_err());
        let fetched = encrypt(&zip_of(&data));
        assert_eq!(decode_chunk(&fetched, &chunk, &KEY).unwrap(), data);
        let wrong = Chunk {
            sha: [0; 20],
            ..chunk
        };
        assert!(decode_chunk(&fetched, &wrong, &KEY).is_err());
        let wrong = Chunk { adler: 1, ..chunk };
        assert!(decode_chunk(&fetched, &wrong, &KEY).is_err());
        assert!(decode_chunk(&fetched, &chunk, &[8; 32]).is_err());
    }

    #[test]
    fn a_manifests_sections_and_encrypted_names_are_read() {
        use base64::Engine;
        let name = base64::engine::general_purpose::STANDARD.encode(encrypt(b"bin\\game.x86_64\0"));
        let payload = proto::ManifestPayload {
            mappings: vec![proto::ManifestFile {
                filename: Some(name),
                size: Some(10),
                flags: Some(FLAG_EXECUTABLE),
                sha_content: Some(vec![1; 20]),
                chunks: vec![proto::ManifestChunk {
                    sha: Some(vec![2; 20]),
                    crc: Some(5),
                    offset: Some(0),
                    cb_original: Some(10),
                    cb_compressed: Some(8),
                }],
                linktarget: None,
            }],
        };
        let metadata = proto::ManifestMetadata {
            depot_id: Some(101),
            gid_manifest: Some(11),
            filenames_encrypted: Some(true),
            cb_disk_original: Some(10),
            cb_disk_compressed: Some(8),
        };
        let mut bytes = Vec::new();
        for (magic, section) in [
            (PAYLOAD_MAGIC, payload.encode_to_vec()),
            (METADATA_MAGIC, metadata.encode_to_vec()),
        ] {
            bytes.extend_from_slice(&magic.to_le_bytes());
            bytes.extend_from_slice(&(section.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&section);
        }
        bytes.extend_from_slice(&END_MAGIC.to_le_bytes());
        let manifest = read_manifest(&unzip(&zip_of(&bytes)).unwrap(), Some(&KEY)).unwrap();
        assert_eq!((manifest.depot, manifest.gid), (101, 11));
        let file = &manifest.files[0];
        assert_eq!(file.path, "bin/game.x86_64");
        assert!(file.is_executable() && !file.is_folder());
        assert_eq!(file.chunks[0].id(), "02".repeat(20));
    }
}
