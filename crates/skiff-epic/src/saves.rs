//! Cloud saves: what Epic keeps of a game's saves, and packing them up.
//!
//! Epic keeps each account's saves for a game as small builds of their own:
//! a manifest named by when it was made
//! (`manifests/2026.11.29-14.05.00.manifest`) and the chunks it lists, in
//! the same formats as a game's build ([`crate::Manifest`]). An upload adds
//! a manifest; earlier ones stay. Where a game keeps its saves comes from
//! its catalogue entry ([`skiff_core::SaveRules`]). The layout follows legendary's
//! `core.py` and `utils/savegame_helper.py`; Epic documents none of it.

use crate::manifest::{CHUNK_MAGIC, MANIFEST_MAGIC, Writer, sha, zlib};
use serde::Deserialize;
use skiff_core::SaveFile;
use std::collections::HashMap;

/// A chunk's data, padded to this size, as Epic's launcher writes them.
const CHUNK_SIZE: usize = 1024 * 1024;
/// The manifest format saves are written in; its chunks go in `ChunksV4`.
const SAVE_VERSION: u32 = 18;

/// Everything Epic holds of an account's saves for a game.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloudFiles {
    files: HashMap<String, RemoteFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct RemoteFile {
    #[serde(rename = "readLink", default)]
    read_link: Option<String>,
    #[serde(rename = "writeLink", default)]
    write_link: Option<String>,
}

#[derive(Deserialize)]
struct FilesReply {
    #[serde(default)]
    files: HashMap<String, RemoteFile>,
}

/// One save in the cloud: a manifest, and when it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudSave {
    /// The manifest's file name, which is its time:
    /// `2026.11.29-14.05.00.manifest`.
    pub name: String,
    /// When it was made, in Unix seconds.
    pub made: u64,
    key: String,
}

impl CloudFiles {
    /// Reads Epic's list of an account's save files for a game.
    pub fn from_json(json: &str) -> Result<CloudFiles, String> {
        let reply: FilesReply =
            serde_json::from_str(json).map_err(|err| format!("Epic's save list: {err}"))?;
        Ok(CloudFiles { files: reply.files })
    }

    /// Every save, oldest first.
    pub fn saves(&self) -> Vec<CloudSave> {
        let mut saves: Vec<CloudSave> = self
            .files
            .keys()
            .filter_map(|key| {
                let (_, name) = key.rsplit_once("/manifests/")?;
                let made = save_time(name)?;
                Some(CloudSave {
                    name: name.to_owned(),
                    made,
                    key: key.clone(),
                })
            })
            .collect();
        saves.sort_by(|a, b| a.made.cmp(&b.made).then_with(|| a.name.cmp(&b.name)));
        saves
    }

    /// The newest save, if there is one.
    pub fn latest(&self) -> Option<CloudSave> {
        self.saves().pop()
    }

    /// Where to read `save`'s manifest.
    pub(crate) fn manifest_link(&self, save: &CloudSave) -> Option<&str> {
        self.files.get(&save.key)?.read_link.as_deref()
    }

    /// Where to read the chunk at `path` (as [`crate::Chunk::path`] gives
    /// it) of `save`: chunks sit beside the `manifests` folder.
    pub(crate) fn chunk_link(&self, save: &CloudSave, path: &str) -> Option<&str> {
        let (base, _) = save.key.rsplit_once("/manifests/")?;
        self.files
            .get(&format!("{base}/{path}"))?
            .read_link
            .as_deref()
    }

    /// The write links in an answer to a request for them, by the names
    /// asked for.
    pub(crate) fn write_links(json: &str) -> Result<HashMap<String, String>, String> {
        let files = CloudFiles::from_json(json)?;
        Ok(files
            .files
            .into_iter()
            .filter_map(|(name, file)| Some((name, file.write_link?)))
            .collect())
    }
}

/// A save's manifest name for Unix time `unix` (UTC), as Epic's launcher
/// names them: `2026.11.29-14.05.00.manifest`.
pub fn save_name(unix: u64) -> String {
    format!("{}.manifest", skiff_core::stamp(unix))
}

/// The Unix time a save's manifest name stands for.
pub(crate) fn save_time(name: &str) -> Option<u64> {
    skiff_core::stamp_time(name.strip_suffix(".manifest")?)
}

/// `files` packed as a save made at `unix`, for `app_name` and the account
/// `account_id`, whose catalogue folder is `folder`: each upload's name
/// and bytes, the chunks first and the manifest last, so a manifest is only
/// uploaded once what it lists is.
pub fn pack(
    app_name: &str,
    account_id: &str,
    folder: &str,
    unix: u64,
    files: &[SaveFile],
) -> Vec<(String, Vec<u8>)> {
    let name = save_name(unix);
    let build_version = name.trim_end_matches(".manifest").to_owned();
    let mut sorted: Vec<&SaveFile> = files.iter().collect();
    sorted.sort_by_key(|file| file.name.to_lowercase());

    // Files are laid end to end and cut into chunks of a megabyte.
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut parts: Vec<Vec<(usize, u32, u32)>> = Vec::new();
    for file in &sorted {
        let mut file_parts = Vec::new();
        let mut at = 0;
        while at < file.data.len() {
            if chunks.last().is_none_or(|chunk| chunk.len() == CHUNK_SIZE) {
                chunks.push(Vec::with_capacity(CHUNK_SIZE));
            }
            let index = chunks.len() - 1;
            let chunk = &mut chunks[index];
            let take = (CHUNK_SIZE - chunk.len()).min(file.data.len() - at);
            file_parts.push((index, chunk.len() as u32, take as u32));
            chunk.extend_from_slice(&file.data[at..at + take]);
            at += take;
        }
        parts.push(file_parts);
    }

    struct Packed {
        guid: [u32; 4],
        hash: u64,
        sha1: [u8; 20],
        group: u8,
        file: Vec<u8>,
    }
    let packed: Vec<Packed> = chunks
        .into_iter()
        .enumerate()
        .map(|(index, mut data)| {
            data.resize(CHUNK_SIZE, 0);
            let sha1 = sha(&data);
            let seed = sha(format!("{account_id}/{app_name}/{name}/{index}/{sha1:?}").as_bytes());
            let word =
                |i: usize| u32::from_be_bytes([seed[i], seed[i + 1], seed[i + 2], seed[i + 3]]);
            let guid = [word(0), word(4), word(8), word(12)];
            let hash = rolling_hash(&data);
            let mut crc = flate2::Crc::new();
            for part in guid {
                crc.update(&part.to_le_bytes());
            }
            let group = (crc.sum() % 100) as u8;
            let file = chunk_file(guid, hash, &data);
            Packed {
                guid,
                hash,
                sha1,
                group,
                file,
            }
        })
        .collect();

    let mut body = Writer::default();
    body.section(|w| {
        w.u8(0);
        w.u32(SAVE_VERSION);
        w.u8(0);
        w.u32(0);
        w.string(&format!("{app_name}{account_id}"));
        w.string(&build_version);
        w.string("");
        w.string("");
        w.u32(0);
        for _ in 0..3 {
            w.string("");
        }
    });
    body.section(|w| {
        w.u8(0);
        w.u32(packed.len() as u32);
        for chunk in &packed {
            for v in chunk.guid {
                w.u32(v);
            }
        }
        for chunk in &packed {
            w.u64(chunk.hash);
        }
        for chunk in &packed {
            w.0.extend(chunk.sha1);
        }
        for chunk in &packed {
            w.u8(chunk.group);
        }
        for _ in &packed {
            w.u32(CHUNK_SIZE as u32);
        }
        for chunk in &packed {
            w.u64(chunk.file.len() as u64);
        }
    });
    body.section(|w| {
        w.u8(0);
        w.u32(sorted.len() as u32);
        for file in &sorted {
            w.string(&file.name);
        }
        for _ in &sorted {
            w.string("");
        }
        for file in &sorted {
            w.0.extend(sha(&file.data));
        }
        for _ in &sorted {
            w.u8(0);
        }
        for _ in &sorted {
            w.u32(0);
        }
        for file_parts in &parts {
            w.u32(file_parts.len() as u32);
            for &(chunk, offset, size) in file_parts {
                w.u32(28);
                for v in packed[chunk].guid {
                    w.u32(v);
                }
                w.u32(offset);
                w.u32(size);
            }
        }
    });
    body.section(|w| {
        w.u8(0);
        w.u32(1);
        w.string("CloudSaveFolder");
        w.string(folder);
    });
    let compressed = zlib(&body.0);
    let mut manifest = Writer::default();
    manifest.u32(MANIFEST_MAGIC);
    manifest.u32(41);
    manifest.u32(body.0.len() as u32);
    manifest.u32(compressed.len() as u32);
    manifest.0.extend(sha(&body.0));
    manifest.u8(1);
    manifest.u32(SAVE_VERSION);
    manifest.0.extend(compressed);

    let mut uploads: Vec<(String, Vec<u8>)> = packed
        .into_iter()
        .map(|chunk| {
            let info = crate::Chunk {
                guid: chunk.guid,
                hash: chunk.hash,
                sha1: chunk.sha1,
                group: chunk.group,
                size: CHUNK_SIZE as u32,
                download_size: chunk.file.len() as u64,
            };
            (info.path(SAVE_VERSION), chunk.file)
        })
        .collect();
    uploads.push((format!("manifests/{name}"), manifest.0));
    uploads
}

/// A chunk file holding `data`, compressed, with both its hashes.
fn chunk_file(guid: [u32; 4], hash: u64, data: &[u8]) -> Vec<u8> {
    let compressed = zlib(data);
    let mut w = Writer::default();
    w.u32(CHUNK_MAGIC);
    w.u32(3);
    w.u32(66);
    w.u32(compressed.len() as u32);
    for v in guid {
        w.u32(v);
    }
    w.u64(hash);
    w.u8(1);
    w.0.extend(sha(data));
    w.u8(3);
    w.u32(data.len() as u32);
    w.0.extend(compressed);
    w.0
}

/// The rolling hash Epic names chunks by, a variant of CRC-64 (ECMA).
fn rolling_hash(data: &[u8]) -> u64 {
    const POLY: u64 = 0xC96C_5795_D787_0F42;
    let table: Vec<u64> = (0..256u64)
        .map(|mut value| {
            for _ in 0..8 {
                value = if value & 1 != 0 {
                    (value >> 1) ^ POLY
                } else {
                    value >> 1
                };
            }
            value
        })
        .collect();
    data.iter().fold(0u64, |hash, &byte| {
        hash.rotate_left(1) ^ table[usize::from(byte)]
    })
}

/// A save's files from its manifest and chunks, each chunk's data looked
/// up by `chunk`; each file checked against its hash.
pub(crate) fn unpack(
    manifest: &crate::Manifest,
    mut chunk: impl FnMut(&crate::Chunk) -> Result<Vec<u8>, String>,
) -> Result<Vec<SaveFile>, String> {
    let mut data: HashMap<usize, Vec<u8>> = HashMap::new();
    let mut files = Vec::with_capacity(manifest.files.len());
    for file in &manifest.files {
        if file
            .name
            .split('/')
            .any(|part| part == ".." || part.is_empty())
        {
            return Err(format!(
                "the save names a file outside its folder: {}",
                file.name
            ));
        }
        let mut contents = Vec::with_capacity(file.size as usize);
        for part in &file.parts {
            let bytes = match data.entry(part.chunk) {
                std::collections::hash_map::Entry::Occupied(found) => found.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let info = manifest
                        .chunks
                        .get(part.chunk)
                        .ok_or("the save lists a chunk it doesn't have")?;
                    slot.insert(chunk(info)?)
                }
            };
            let (start, end) = (
                part.offset as usize,
                part.offset as usize + part.size as usize,
            );
            contents.extend_from_slice(
                bytes
                    .get(start..end)
                    .ok_or("a save file runs past its chunk")?,
            );
        }
        if sha(&contents) != file.sha1 {
            return Err(format!("{} doesn't match its hash", file.name));
        }
        files.push(SaveFile {
            name: file.name.clone(),
            data: contents,
        });
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Manifest, decode_chunk};

    #[test]
    fn save_names_are_utc_times() {
        assert_eq!(save_name(0), "1970.01.01-00.00.00.manifest");
        assert_eq!(save_name(1_796_047_500), "2026.11.30-14.05.00.manifest");
        assert_eq!(
            save_time("2026.11.30-14.05.00.manifest"),
            Some(1_796_047_500)
        );
        assert_eq!(
            save_time("2024.02.29-23.59.59.manifest"),
            Some(1_709_251_199)
        );
        assert_eq!(save_time(&save_name(1_709_251_199)), Some(1_709_251_199));
        assert_eq!(save_time("notes.txt"), None);
        assert_eq!(save_time("2026.13.01-00.00.00.manifest"), None);
    }

    #[test]
    fn the_rolling_hash_matches_epics() {
        // From legendary's get_hash.
        assert_eq!(rolling_hash(b""), 0);
        assert_eq!(rolling_hash(b"a"), 0x2CAF_2504_4A02_145C);
        assert_eq!(rolling_hash(b"abc"), 0xBC9D_3899_0981_33A7);
    }

    #[test]
    fn a_packed_save_reads_back() {
        let big: Vec<u8> = (0..CHUNK_SIZE + 10).map(|i| (i % 251) as u8).collect();
        let files = [
            SaveFile {
                name: "Slot1/save.dat".into(),
                data: big.clone(),
            },
            SaveFile {
                name: "options.ini".into(),
                data: b"volume=7".to_vec(),
            },
            SaveFile {
                name: "empty.txt".into(),
                data: Vec::new(),
            },
        ];
        let uploads = pack("Morganite", "acct", "{InstallDir}", 1_796_047_500, &files);
        let (last, _) = uploads.last().unwrap();
        assert_eq!(last, "manifests/2026.11.30-14.05.00.manifest");
        assert!(
            uploads[..uploads.len() - 1]
                .iter()
                .all(|(name, _)| name.starts_with("ChunksV4/"))
        );
        let manifest = Manifest::parse(&uploads.last().unwrap().1).unwrap();
        assert_eq!(manifest.app_name, "Morganiteacct");
        assert_eq!(manifest.build_version, "2026.11.30-14.05.00");
        assert_eq!(manifest.chunks.len(), 2);
        let by_path: HashMap<String, Vec<u8>> = uploads.iter().cloned().collect();
        let unpacked = unpack(&manifest, |chunk| {
            assert_eq!(
                chunk.hash,
                rolling_hash(&{
                    let file = &by_path[&chunk.path(manifest.version)];
                    decode_chunk(file, chunk).unwrap()
                })
            );
            decode_chunk(&by_path[&chunk.path(manifest.version)], chunk).map_err(|e| e.0)
        })
        .unwrap();
        let names: Vec<&str> = unpacked.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["empty.txt", "options.ini", "Slot1/save.dat"]);
        assert_eq!(unpacked[1].data, b"volume=7");
        assert_eq!(unpacked[2].data, big);
    }

    #[test]
    fn the_newest_save_is_found_and_its_chunks_beside_it() {
        let json = r#"{"files":{
            "acct/x/Morganite/manifests/2026.01.02-00.00.00.manifest":{"readLink":"https://r/2"},
            "acct/x/Morganite/manifests/2025.12.31-23.00.00.manifest":{"readLink":"https://r/1"},
            "acct/x/Morganite/ChunksV4/07/AB_CD.chunk":{"readLink":"https://r/c"},
            "acct/x/Morganite/notes.txt":{"readLink":"https://r/n"}
        }}"#;
        let files = CloudFiles::from_json(json).unwrap();
        assert_eq!(files.saves().len(), 2);
        let latest = files.latest().unwrap();
        assert_eq!(latest.name, "2026.01.02-00.00.00.manifest");
        assert_eq!(files.manifest_link(&latest), Some("https://r/2"));
        assert_eq!(
            files.chunk_link(&latest, "ChunksV4/07/AB_CD.chunk"),
            Some("https://r/c")
        );
        assert_eq!(
            CloudFiles::from_json(r#"{"files":{}}"#).unwrap().latest(),
            None
        );
    }

    #[test]
    fn a_save_naming_files_outside_its_folder_is_refused() {
        let uploads = pack(
            "G",
            "a",
            "{InstallDir}",
            0,
            &[SaveFile {
                name: "../evil".into(),
                data: b"x".to_vec(),
            }],
        );
        let manifest = Manifest::parse(&uploads.last().unwrap().1).unwrap();
        assert!(unpack(&manifest, |_| Ok(vec![0; CHUNK_SIZE])).is_err());
    }
}
