//! Epic's build manifests: which files a build has, which chunks each is cut
//! from, and the hashes to check them by; and the chunk files themselves.
//!
//! A manifest is binary: a 41-byte header, then a body, usually
//! zlib-compressed, holding four sections in turn: the build's details
//! (`meta`), the chunk list, the file list and custom fields. Lists are
//! stored column by column (every chunk's identifier, then every chunk's
//! hash, and so on). Strings are Unreal `FString`s: a signed length, then
//! that many bytes of ASCII, or (for a negative length) UTF-16, either way
//! ending in a NUL. The layout follows legendary's `models/manifest.py` and
//! `models/chunk.py`, which document Epic's format; Epic publishes none.

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Write};

pub(crate) const MANIFEST_MAGIC: u32 = 0x44BE_C00C;
pub(crate) const CHUNK_MAGIC: u32 = 0xB1FE_3AA2;
/// The most a manifest's body or a chunk may be once decompressed.
const MAX_UNCOMPRESSED: usize = 512 * 1024 * 1024;

/// What's wrong with a manifest or chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatError(pub String);

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for FormatError {}

fn bad(message: impl Into<String>) -> FormatError {
    FormatError(message.into())
}

/// A build of a game, as its manifest lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The format's version; it also picks the chunks' folder on the CDN.
    pub version: u32,
    /// The launcher's name for the game.
    pub app_name: String,
    /// This build's version.
    pub build_version: String,
    /// The program to start, relative to the install folder.
    pub launch_exe: String,
    /// Arguments the store passes it.
    pub launch_command: String,
    /// Every chunk the build is cut into.
    pub chunks: Vec<Chunk>,
    /// Every file, in the manifest's order.
    pub files: Vec<File>,
}

/// One chunk of a build: a piece of up to a megabyte or so, stored
/// compressed on Epic's CDN, that files are cut from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chunk {
    /// Its identifier.
    pub guid: [u32; 4],
    /// Its rolling hash, part of its name on the CDN.
    pub hash: u64,
    /// SHA-1 of its data.
    pub sha1: [u8; 20],
    /// Its folder on the CDN.
    pub group: u8,
    /// Its data's size.
    pub size: u32,
    /// The size of its file on the CDN.
    pub download_size: u64,
}

impl Chunk {
    /// Its path on the CDN, under a build's base URL, for a manifest of
    /// `version`.
    pub fn path(&self, version: u32) -> String {
        let folder = match version {
            15.. => "ChunksV4",
            6.. => "ChunksV3",
            3.. => "ChunksV2",
            _ => "Chunks",
        };
        format!(
            "{folder}/{:02}/{:016X}_{:08X}{:08X}{:08X}{:08X}.chunk",
            self.group, self.hash, self.guid[0], self.guid[1], self.guid[2], self.guid[3]
        )
    }
}

/// One file of a build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Its path in the install folder, with `/` between folders.
    pub name: String,
    /// SHA-1 of its contents.
    pub sha1: [u8; 20],
    /// Install tags: optional parts of a build (languages, extras) a file
    /// belongs to; empty for a file every install has.
    pub install_tags: Vec<String>,
    /// The pieces of chunks it's made of, in order.
    pub parts: Vec<Part>,
    /// Its size: the sum of its parts.
    pub size: u64,
}

/// A piece of a chunk, as part of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    /// The chunk, as an index into [`Manifest::chunks`].
    pub chunk: usize,
    /// Where in the chunk's data the piece starts.
    pub offset: u32,
    /// How long it is.
    pub size: u32,
}

impl Manifest {
    /// Every byte the build's files take.
    pub fn install_size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Reads a manifest from its bytes.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, FormatError> {
        let mut header = Reader::new(bytes);
        if header.u32()? != MANIFEST_MAGIC {
            if bytes.first() == Some(&b'{') {
                return Err(bad(
                    "this build has an old JSON manifest, which Skiff can't read yet",
                ));
            }
            return Err(bad("not an Epic manifest"));
        }
        let header_size = header.u32()? as usize;
        let size_uncompressed = header.u32()? as usize;
        let size_compressed = header.u32()? as usize;
        let sha1 = header.array::<20>()?;
        let stored_as = header.u8()?;
        let version = header.u32()?;
        let stored = bytes
            .get(header_size..)
            .ok_or_else(|| bad("the manifest ends inside its header"))?;
        let body = if stored_as & 1 != 0 {
            inflate(
                stored
                    .get(..size_compressed)
                    .ok_or_else(|| bad("the manifest's body is cut short"))?,
                size_uncompressed,
            )?
        } else {
            stored
                .get(..size_uncompressed)
                .ok_or_else(|| bad("the manifest's body is cut short"))?
                .to_vec()
        };
        if body.len() != size_uncompressed {
            return Err(bad("the manifest's body isn't the size its header says"));
        }
        if <[u8; 20]>::from(Sha1::digest(&body)) != sha1 {
            return Err(bad("the manifest's body doesn't match its hash"));
        }
        let mut reader = Reader::new(&body);
        let meta = Meta::read(&mut reader)?;
        let chunks = read_chunks(&mut reader)?;
        let index: HashMap<[u32; 4], usize> = chunks
            .iter()
            .enumerate()
            .map(|(index, chunk)| (chunk.guid, index))
            .collect();
        let files = read_files(&mut reader, &index)?;
        Ok(Manifest {
            version,
            app_name: meta.app_name,
            build_version: meta.build_version,
            launch_exe: meta.launch_exe,
            launch_command: meta.launch_command,
            chunks,
            files,
        })
    }
}

/// The parts of the manifest's details Skiff uses.
struct Meta {
    app_name: String,
    build_version: String,
    launch_exe: String,
    launch_command: String,
}

impl Meta {
    fn read(reader: &mut Reader<'_>) -> Result<Meta, FormatError> {
        let start = reader.at;
        let size = reader.u32()? as usize;
        let _data_version = reader.u8()?;
        let _feature_level = reader.u32()?;
        let _is_file_data = reader.u8()?;
        let _app_id = reader.u32()?;
        let app_name = reader.string()?;
        let build_version = reader.string()?;
        let launch_exe = reader.string()?;
        let launch_command = reader.string()?;
        // Prerequisites, a build identifier and an uninstall action follow,
        // by version; the size says where the section ends.
        reader.seek(start + size)?;
        Ok(Meta {
            app_name,
            build_version,
            launch_exe,
            launch_command,
        })
    }
}

fn read_chunks(reader: &mut Reader<'_>) -> Result<Vec<Chunk>, FormatError> {
    let start = reader.at;
    let size = reader.u32()? as usize;
    let _version = reader.u8()?;
    let count = reader.count()?;
    let guids = (0..count)
        .map(|_| Ok([reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?]))
        .collect::<Result<Vec<_>, FormatError>>()?;
    let hashes = (0..count)
        .map(|_| reader.u64())
        .collect::<Result<Vec<_>, _>>()?;
    let shas = (0..count)
        .map(|_| reader.array::<20>())
        .collect::<Result<Vec<_>, _>>()?;
    let groups = (0..count)
        .map(|_| reader.u8())
        .collect::<Result<Vec<_>, _>>()?;
    let sizes = (0..count)
        .map(|_| reader.u32())
        .collect::<Result<Vec<_>, _>>()?;
    let download_sizes = (0..count)
        .map(|_| reader.u64())
        .collect::<Result<Vec<_>, _>>()?;
    reader.seek(start + size)?;
    Ok((0..count)
        .map(|i| Chunk {
            guid: guids[i],
            hash: hashes[i],
            sha1: shas[i],
            group: groups[i],
            size: sizes[i],
            download_size: download_sizes[i],
        })
        .collect())
}

fn read_files(
    reader: &mut Reader<'_>,
    chunks: &HashMap<[u32; 4], usize>,
) -> Result<Vec<File>, FormatError> {
    let start = reader.at;
    let size = reader.u32()? as usize;
    let _version = reader.u8()?;
    let count = reader.count()?;
    let names = (0..count)
        .map(|_| reader.string())
        .collect::<Result<Vec<_>, _>>()?;
    let _symlink_targets = (0..count)
        .map(|_| reader.string())
        .collect::<Result<Vec<_>, _>>()?;
    let shas = (0..count)
        .map(|_| reader.array::<20>())
        .collect::<Result<Vec<_>, _>>()?;
    let _flags = (0..count)
        .map(|_| reader.u8())
        .collect::<Result<Vec<_>, _>>()?;
    let mut tags = Vec::with_capacity(count);
    for _ in 0..count {
        let n = reader.count()?;
        tags.push(
            (0..n)
                .map(|_| reader.string())
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    let mut parts = Vec::with_capacity(count);
    for _ in 0..count {
        let n = reader.count()?;
        let mut file_parts = Vec::with_capacity(n);
        for _ in 0..n {
            let part_start = reader.at;
            let part_size = reader.u32()? as usize;
            let guid = [reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?];
            let offset = reader.u32()?;
            let size = reader.u32()?;
            reader.seek(part_start + part_size)?;
            let chunk = *chunks
                .get(&guid)
                .ok_or_else(|| bad("a file uses a chunk the manifest doesn't list"))?;
            file_parts.push(Part {
                chunk,
                offset,
                size,
            });
        }
        parts.push(file_parts);
    }
    // MD5s, MIME types and SHA-256s follow, by version.
    reader.seek(start + size)?;
    Ok(names
        .into_iter()
        .zip(shas)
        .zip(tags)
        .zip(parts)
        .map(|(((name, sha1), install_tags), parts)| File {
            size: parts.iter().map(|part| u64::from(part.size)).sum(),
            name: name.replace('\\', "/"),
            sha1,
            install_tags,
            parts,
        })
        .collect())
}

/// A chunk file's data: decompressed, and checked against `chunk`'s size
/// and hash.
pub fn decode_chunk(bytes: &[u8], chunk: &Chunk) -> Result<Vec<u8>, FormatError> {
    let mut reader = Reader::new(bytes);
    if reader.u32()? != CHUNK_MAGIC {
        return Err(bad("not an Epic chunk"));
    }
    let header_version = reader.u32()?;
    let header_size = reader.u32()? as usize;
    let compressed_size = reader.u32()? as usize;
    let guid = [reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?];
    let _hash = reader.u64()?;
    let stored_as = reader.u8()?;
    if guid != chunk.guid {
        return Err(bad("the CDN sent a different chunk"));
    }
    if stored_as & 2 != 0 {
        return Err(bad("the chunk is encrypted"));
    }
    let _ = header_version;
    let stored = bytes
        .get(header_size..header_size + compressed_size)
        .ok_or_else(|| bad("the chunk is cut short"))?;
    let data = if stored_as & 1 != 0 {
        inflate(stored, chunk.size as usize)?
    } else {
        stored.to_vec()
    };
    if data.len() != chunk.size as usize {
        return Err(bad("the chunk isn't the size the manifest says"));
    }
    if <[u8; 20]>::from(Sha1::digest(&data)) != chunk.sha1 {
        return Err(bad("the chunk doesn't match its hash"));
    }
    Ok(data)
}

/// Decompresses zlib `data`, expecting about `expected` bytes.
fn inflate(data: &[u8], expected: usize) -> Result<Vec<u8>, FormatError> {
    let mut out = Vec::with_capacity(expected.min(MAX_UNCOMPRESSED));
    ZlibDecoder::new(data)
        .take(MAX_UNCOMPRESSED as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|err| bad(format!("couldn't decompress: {err}")))?;
    if out.len() > MAX_UNCOMPRESSED {
        return Err(bad("decompresses to more than Skiff accepts"));
    }
    Ok(out)
}

/// Reads little-endian values from bytes, failing rather than running past
/// their end.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], FormatError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| bad("the data ends early"))?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], FormatError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, FormatError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, FormatError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, FormatError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// A count of things to follow, checked against what's left so a
    /// damaged count can't ask for gigabytes.
    fn count(&mut self) -> Result<usize, FormatError> {
        let count = self.u32()? as usize;
        if count > self.bytes.len() - self.at {
            return Err(bad("a count runs past the data"));
        }
        Ok(count)
    }

    fn string(&mut self) -> Result<String, FormatError> {
        let length = i32::from_le_bytes(self.array()?);
        match length {
            0 => Ok(String::new()),
            1.. => {
                let bytes = self.take(length as usize)?;
                let text = bytes.strip_suffix(&[0]).unwrap_or(bytes);
                String::from_utf8(text.to_vec()).map_err(|_| bad("a string isn't text"))
            }
            _ => {
                let units = length.unsigned_abs() as usize;
                let bytes = self.take(
                    units
                        .checked_mul(2)
                        .ok_or_else(|| bad("a string is too long"))?,
                )?;
                let mut units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes(*pair))
                    .collect();
                if units.last() == Some(&0) {
                    units.pop();
                }
                String::from_utf16(&units).map_err(|_| bad("a string isn't text"))
            }
        }
    }

    fn seek(&mut self, to: usize) -> Result<(), FormatError> {
        if to > self.bytes.len() || to < self.at.min(to) {
            return Err(bad("a section runs past the data"));
        }
        self.at = to;
        Ok(())
    }
}

/// Writes the format, as Epic does: for save uploads, and for tests.
#[derive(Default)]
pub(crate) struct Writer(pub(crate) Vec<u8>);

impl Writer {
    pub(crate) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }
    pub(crate) fn string(&mut self, s: &str) {
        if s.is_empty() {
            self.u32(0);
        } else if s.is_ascii() {
            self.u32(s.len() as u32 + 1);
            self.0.extend(s.as_bytes());
            self.0.push(0);
        } else {
            let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
            self.0.extend((-(units.len() as i32)).to_le_bytes());
            for unit in units {
                self.0.extend(unit.to_le_bytes());
            }
        }
    }
    /// A section: its size first, counting itself.
    pub(crate) fn section(&mut self, body: impl FnOnce(&mut Writer)) {
        let mut inner = Writer::default();
        body(&mut inner);
        self.u32(inner.0.len() as u32 + 4);
        self.0.extend(inner.0);
    }
}

pub(crate) fn zlib(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    // Writing to memory can't fail.
    let _ = encoder.write_all(data);
    encoder.finish().unwrap_or_default()
}

pub(crate) fn sha(data: &[u8]) -> [u8; 20] {
    Sha1::digest(data).into()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A manifest of `files`, each a name and its contents, every file one
    /// chunk; and the chunks' data.
    pub(crate) fn manifest(files: &[(&str, &[u8])]) -> (Vec<u8>, Vec<Vec<u8>>) {
        let guid = |i: usize| [i as u32 + 1, 0xAAAA, 0xBBBB, 0xCCCC];
        let mut body = Writer::default();
        body.section(|w| {
            w.u8(2);
            w.u32(21);
            w.u8(0);
            w.u32(0);
            w.string("Sample");
            w.string("1.0.0-ünïcode");
            w.string("Bin/Game.exe");
            w.string("-epic");
            w.u32(0);
            for _ in 0..3 {
                w.string("");
            }
            w.string("build");
            w.string("");
            w.string("");
        });
        body.section(|w| {
            w.u8(0);
            w.u32(files.len() as u32);
            for i in 0..files.len() {
                for v in guid(i) {
                    w.u32(v);
                }
            }
            for i in 0..files.len() {
                w.u64(0x1234_0000 + i as u64);
            }
            for (_, data) in files {
                w.0.extend(sha(data));
            }
            for _ in files {
                w.u8(7);
            }
            for (_, data) in files {
                w.u32(data.len() as u32);
            }
            for (_, data) in files {
                w.u64(zlib(data).len() as u64 + 66);
            }
        });
        body.section(|w| {
            w.u8(0);
            w.u32(files.len() as u32);
            for (name, _) in files {
                w.string(name);
            }
            for _ in files {
                w.string("");
            }
            for (_, data) in files {
                w.0.extend(sha(data));
            }
            for _ in files {
                w.u8(0);
            }
            for _ in files {
                w.u32(0);
            }
            for (i, (_, data)) in files.iter().enumerate() {
                w.u32(1);
                w.u32(28);
                for v in guid(i) {
                    w.u32(v);
                }
                w.u32(0);
                w.u32(data.len() as u32);
            }
        });
        body.section(|w| {
            w.u8(0);
            w.u32(0);
        });
        let compressed = zlib(&body.0);
        let mut out = Writer::default();
        out.u32(MANIFEST_MAGIC);
        out.u32(41);
        out.u32(body.0.len() as u32);
        out.u32(compressed.len() as u32);
        out.0.extend(sha(&body.0));
        out.u8(1);
        out.u32(21);
        out.0.extend(compressed);
        let chunks = files
            .iter()
            .enumerate()
            .map(|(i, (_, data))| chunk_file(guid(i), data))
            .collect();
        (out.0, chunks)
    }

    /// A chunk file holding `data`, compressed, as the CDN serves it.
    pub(crate) fn chunk_file(guid: [u32; 4], data: &[u8]) -> Vec<u8> {
        let compressed = zlib(data);
        let mut w = Writer::default();
        w.u32(CHUNK_MAGIC);
        w.u32(3);
        w.u32(66);
        w.u32(compressed.len() as u32);
        for v in guid {
            w.u32(v);
        }
        w.u64(0);
        w.u8(1);
        w.0.extend(sha(data));
        w.u8(3);
        w.u32(data.len() as u32);
        assert_eq!(w.0.len(), 66);
        w.0.extend(compressed);
        w.0
    }

    #[test]
    fn a_manifest_lists_its_files_and_chunks() {
        let (bytes, chunks) = manifest(&[("Bin\\Game.exe", b"MZ program"), ("Data/a.pak", b"pak")]);
        let manifest = Manifest::parse(&bytes).unwrap();
        assert_eq!(manifest.app_name, "Sample");
        assert_eq!(manifest.build_version, "1.0.0-ünïcode");
        assert_eq!(manifest.launch_exe, "Bin/Game.exe");
        assert_eq!(manifest.version, 21);
        assert_eq!(manifest.files.len(), 2);
        assert_eq!(manifest.files[0].name, "Bin/Game.exe");
        assert_eq!(manifest.files[0].size, 10);
        assert_eq!(manifest.install_size(), 13);
        let chunk = manifest.chunks[manifest.files[1].parts[0].chunk];
        assert_eq!(chunk.group, 7);
        assert_eq!(
            chunk.path(21),
            "ChunksV4/07/0000000012340001_000000020000AAAA0000BBBB0000CCCC.chunk"
        );
        assert!(chunk.path(5).starts_with("ChunksV2/"));
        assert_eq!(decode_chunk(&chunks[1], &chunk).unwrap(), b"pak");
    }

    #[test]
    fn damage_is_refused() {
        let (mut bytes, chunks) = manifest(&[("a", b"data")]);
        assert!(Manifest::parse(&bytes[..30]).is_err());
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        assert!(Manifest::parse(&bytes).is_err());
        assert!(
            Manifest::parse(b"{\"ManifestFileVersion\":1}")
                .unwrap_err()
                .0
                .contains("JSON")
        );
        let (good, _) = manifest(&[("a", b"data")]);
        let chunk = Manifest::parse(&good).unwrap().chunks[0];
        let mut wrong = chunk;
        wrong.sha1[0] ^= 1;
        assert!(decode_chunk(&chunks[0], &wrong).is_err());
        let mut other = chunk;
        other.guid[0] += 1;
        assert!(decode_chunk(&chunks[0], &other).is_err());
    }
}
