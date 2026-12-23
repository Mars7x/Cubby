//! Epic's side of installing: a game's (or DLC's) current build from its
//! manifest, its chunks from Epic's CDN, the manifest kept as the build's
//! record, optional parts by their install tags (the selective download
//! file), and the sizes the install dialog shows.

use super::record::Sizes;
use super::service::Epic;
use super::{EpicBuild, store_error};
use crate::Service;
use crate::services::{Build, BuildFiles, InstallSizes, Installs};
use cubby_core::{ByteCount, GameId, Source};
use cubby_install::{Part, Plan, PlanChunk, PlanFile};
use cubby_proto::{Error, ErrorKind};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// The chunks of an Epic build, fetched from Epic's CDN.
struct EpicChunks {
    client: cubby_epic::Client,
    build: cubby_epic::Build,
    version: u32,
    chunks: Vec<cubby_epic::Chunk>,
}

impl cubby_install::Source for EpicChunks {
    fn fetch(&self, index: usize) -> Result<Vec<u8>, String> {
        self.client
            .chunk(&self.build, self.version, &self.chunks[index])
            .map_err(|err| err.to_string())
    }

    /// While the first is slow: from Epic's next CDN.
    fn fetch_again(&self, index: usize) -> Result<Vec<u8>, String> {
        self.client
            .chunk_from(&self.build, self.version, &self.chunks[index], 1)
            .map_err(|err| err.to_string())
    }
}

impl Installs for Epic {
    fn build(
        &self,
        service: &Service,
        game: &GameId,
        add_on: Option<&str>,
        // Epic's games are Windows builds.
        _platform: cubby_core::Platform,
    ) -> Result<Build, Error> {
        let epic = match add_on {
            None => service.epic_build(game)?,
            Some(app) => service.dlc_build(game, app)?,
        };
        Ok(Build {
            files: files(&epic.manifest),
            chunks: Box::new(EpicChunks {
                client: epic.client.clone(),
                build: epic.build.clone(),
                version: epic.manifest.version,
                chunks: epic.manifest.chunks.clone(),
            }),
            record: epic.bytes.clone(),
            handle: Box::new(epic),
        })
    }

    fn read_record(&self, record: &[u8]) -> Result<BuildFiles, String> {
        cubby_epic::Manifest::parse(record)
            .map(|manifest| files(&manifest))
            .map_err(|err| err.to_string())
    }

    fn record_file(
        &self,
        service: &Service,
        game: &GameId,
        add_on: Option<&str>,
    ) -> Option<PathBuf> {
        // A DLC's manifest is kept beside its game's, by its own app name.
        let key = match add_on {
            None => game.clone(),
            Some(app) => GameId::new(Source::Epic, app).ok()?,
        };
        service.manifest_file(&key)
    }

    fn chosen_tags(
        &self,
        build: &Build,
        options: &[String],
    ) -> Result<Option<BTreeSet<String>>, Error> {
        let epic = build
            .handle
            .downcast_ref::<EpicBuild>()
            .ok_or_else(|| Error::new(ErrorKind::Internal, "not an Epic build"))?;
        let parts = epic
            .client
            .optional_parts(&epic.build, &language())
            .map_err(|err| {
                Error::new(
                    ErrorKind::Store,
                    format!("couldn't read the game's optional parts: {err}"),
                )
            })?;
        Ok(parts.map(|parts| cubby_epic::chosen_tags(&parts, options)))
    }

    // Epic's games are Windows builds.
    fn install_sizes(
        &self,
        service: &Service,
        game: &GameId,
        _platform: cubby_core::Platform,
    ) -> Result<InstallSizes, Error> {
        service.epic_install_sizes(game)
    }

    fn known_sizes(
        &self,
        service: &Service,
        game: &GameId,
        _platform: cubby_core::Platform,
    ) -> Option<InstallSizes> {
        service
            .library()
            .get(game)?
            .services
            .epic
            .as_ref()?
            .catalog
            .as_ref()?
            .sizes
            .clone()
            .filter(|sizes| sizes.selective)
            .map(|sizes| InstallSizes {
                download: sizes.download,
                size: sizes.size,
                parts: sizes.parts,
            })
    }
}

/// An Epic manifest's files, as the install engine plans them.
fn files(manifest: &cubby_epic::Manifest) -> BuildFiles {
    BuildFiles {
        version: manifest.build_version.clone(),
        plan: Plan {
            files: manifest
                .files
                .iter()
                .map(|file| PlanFile {
                    executable: false,
                    path: file.name.clone(),
                    sha1: file.sha1,
                    parts: file
                        .parts
                        .iter()
                        .map(|part| Part {
                            chunk: part.chunk,
                            offset: part.offset,
                            size: part.size,
                        })
                        .collect(),
                })
                .collect(),
            chunks: manifest
                .chunks
                .iter()
                .map(|chunk| PlanChunk {
                    sha1: Some(chunk.sha1),
                    size: chunk.size,
                    download_size: chunk.download_size,
                    ..PlanChunk::default()
                })
                .collect(),
            ..Plan::default()
        },
        tags: manifest
            .files
            .iter()
            .map(|file| file.install_tags.clone())
            .collect(),
        launch: (!manifest.launch_exe.is_empty()).then(|| manifest.launch_exe.replace('\\', "/")),
    }
}

impl Service {
    /// The current build of `game`'s DLC `app`, with its manifest.
    pub(crate) fn dlc_build(&self, game: &GameId, app: &str) -> Result<EpicBuild, Error> {
        let failed = |message: String| Error::new(ErrorKind::Store, message);
        let dlc = self
            .library()
            .get(game)
            .and_then(|entry| entry.services.epic.as_ref())
            .and_then(|epic| epic.dlc.iter().find(|dlc| dlc.app_name == app).cloned())
            .ok_or_else(|| {
                failed("Cubby doesn't know this DLC; try again after the library refreshes".into())
            })?;
        let session = self.fresh_session()?.ok_or_else(|| {
            Error::new(ErrorKind::NotSignedIn, "sign in to Epic to install its DLC")
        })?;
        let client = self.epic_client();
        let item = cubby_epic::LibraryItem {
            app_name: dlc.app_name.clone(),
            namespace: dlc.namespace,
            catalog_item_id: dlc.catalog_item_id,
        };
        let build = client
            .build(&session, &item)
            .map_err(|err| failed(err.to_string()))?;
        let key = GameId::new(Source::Epic, app).map_err(|err| failed(err.to_string()))?;
        let (bytes, manifest) = match super::recent_manifest(&key, &build.version) {
            Some(known) => known,
            None => {
                let (bytes, manifest) = client
                    .manifest(&build)
                    .map_err(|err| failed(err.to_string()))?;
                super::keep_manifest(&key, &build.version, &bytes, &manifest);
                (bytes, manifest)
            }
        };
        Ok(EpicBuild {
            client,
            build,
            bytes,
            manifest,
        })
    }

    /// What installing `game`'s current build takes, from its manifest;
    /// kept with the game's catalogue record, so it's read once per build.
    fn epic_install_sizes(&self, game: &GameId) -> Result<InstallSizes, Error> {
        let epic = self.epic_build(game)?;
        let parts = epic
            .client
            .optional_parts(&epic.build, &language())
            .map_err(store_error)?;
        let mut sizes = sizes_of_parts(&epic.manifest, parts.as_deref());
        // Then its DLC: one with files of its own, measured from its
        // build; an unlock, as it is.
        let owned: Vec<super::record::Dlc> = self
            .library()
            .get(game)
            .and_then(|entry| entry.services.epic.as_ref())
            .map(|epic| epic.dlc.clone())
            .unwrap_or_default();
        for dlc in owned {
            let (download, size) = if dlc.installable {
                match self.dlc_build(game, &dlc.app_name) {
                    Ok(build) => (
                        build
                            .manifest
                            .chunks
                            .iter()
                            .map(|chunk| chunk.download_size)
                            .sum(),
                        build.manifest.install_size(),
                    ),
                    Err(_) => continue,
                }
            } else {
                (0, 0)
            };
            sizes.parts.push(cubby_proto::OptionalPart {
                id: format!("{}{}", crate::installs::DLC_PREFIX, dlc.app_name),
                title: dlc.title,
                description: if dlc.installable {
                    "DLC".to_owned()
                } else {
                    "DLC, included with your account".to_owned()
                },
                default: false,
                download: ByteCount(download),
                size: ByteCount(size),
                dlc: true,
                installable: dlc.installable,
            });
        }
        let build = epic.build.version.clone();
        let kept = sizes.clone();
        let _ = self.edit_library(|entries| {
            if let Some(catalog) = entries
                .get_mut(game)
                .and_then(|entry| entry.services.epic.as_mut())
                .and_then(|epic| epic.catalog.as_mut())
                .filter(|catalog| catalog.build == build)
            {
                catalog.sizes = Some(kept);
            }
        });
        Ok(InstallSizes {
            download: sizes.download,
            size: sizes.size,
            parts: sizes.parts,
        })
    }
}

/// What a build takes with its required parts, and each optional part
/// besides (`parts`: its selective download parts; `None`, the whole
/// build). A chunk shared by several files is downloaded once, so it
/// counts once.
fn sizes_of_parts(
    manifest: &cubby_epic::Manifest,
    parts: Option<&[cubby_epic::OptionalPart]>,
) -> Sizes {
    let measure = |tags: Option<&std::collections::BTreeSet<String>>| {
        let mut chunks = std::collections::HashSet::new();
        let mut size = 0;
        for file in &manifest.files {
            if tags.is_none_or(|tags| cubby_epic::is_included(&file.install_tags, tags)) {
                size += file.size;
                chunks.extend(file.parts.iter().map(|part| part.chunk));
            }
        }
        let download: u64 = chunks
            .iter()
            .filter_map(|index| manifest.chunks.get(*index))
            .map(|chunk| chunk.download_size)
            .sum();
        (download, size)
    };
    let Some(parts) = parts else {
        let (download, size) = measure(None);
        return Sizes {
            download,
            size,
            parts: Vec::new(),
            selective: true,
        };
    };
    let base_tags = cubby_epic::chosen_tags(parts, &[]);
    let (download, size) = measure(Some(&base_tags));
    let optional = parts
        .iter()
        .filter(|part| !part.required)
        .map(|part| {
            let mut tags = base_tags.clone();
            tags.extend(part.tags.iter().cloned());
            let (with_download, with_size) = measure(Some(&tags));
            cubby_proto::OptionalPart {
                id: part.id.clone(),
                title: part.title.clone(),
                description: part.description.clone(),
                default: part.default,
                download: ByteCount(with_download.saturating_sub(download)),
                size: ByteCount(with_size.saturating_sub(size)),
                dlc: false,
                installable: true,
            }
        })
        .collect();
    Sizes {
        download,
        size,
        parts: optional,
        selective: true,
    }
}

/// The language for a build's optional parts' names: the user's, from
/// `LANG` (`de_DE.UTF-8` is `de`), else English.
fn language() -> String {
    std::env::var("LANG")
        .ok()
        .and_then(|lang| lang.split(['_', '.', '-']).next().map(str::to_lowercase))
        .filter(|lang| lang.len() == 2)
        .unwrap_or_else(|| "en".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tagged(name: &str, tags: &[&str], chunk: usize, size: u32) -> cubby_epic::File {
        cubby_epic::File {
            name: name.into(),
            sha1: [0; 20],
            install_tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            parts: vec![cubby_epic::Part {
                chunk,
                offset: 0,
                size,
            }],
            size: u64::from(size),
        }
    }

    #[test]
    fn sizes_count_the_required_parts_then_each_optional_one() {
        let chunk = |download: u64| cubby_epic::Chunk {
            guid: [0; 4],
            hash: 0,
            sha1: [0; 20],
            group: 0,
            size: 1,
            download_size: download,
        };
        let manifest = cubby_epic::Manifest {
            version: 21,
            app_name: "G".into(),
            build_version: "1".into(),
            launch_exe: String::new(),
            launch_command: String::new(),
            chunks: vec![chunk(10), chunk(20), chunk(40), chunk(80)],
            files: vec![
                tagged("core.pak", &[], 0, 100),
                tagged("start.pak", &["Startup"], 1, 200),
                tagged("hq.pak", &["HighOptional"], 2, 400),
                // Streamed by the game: in no part, never installed.
                tagged("stream.pak", &["OnDemand"], 3, 800),
            ],
        };
        let parts = cubby_epic::parse_selective(
            r#"{"Data":[
                {"Title":"Core","IsRequired":"true","UniqueId":"CORE","Tags":["Startup",""]},
                {"Title":"High Quality","IsRequired":"false","UniqueId":"HQ","Tags":["HighOptional"]}]}"#,
            "en",
        )
        .unwrap();
        let sizes = sizes_of_parts(&manifest, Some(&parts));
        assert_eq!((sizes.download, sizes.size), (30, 300));
        assert_eq!(sizes.parts.len(), 1);
        assert_eq!(sizes.parts[0].id, "HQ");
        assert_eq!(
            (sizes.parts[0].download.0, sizes.parts[0].size.0),
            (40, 400)
        );
        // Without a selective download file, the whole build.
        let whole = sizes_of_parts(&manifest, None);
        assert_eq!((whole.download, whole.size), (150, 1500));
    }
}
