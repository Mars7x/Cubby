//! What to install: files, each cut from pieces of chunks.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// A build to install.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    /// Every file, in the order they're written.
    pub files: Vec<PlanFile>,
    /// Every chunk the files are cut from.
    pub chunks: Vec<PlanChunk>,
    /// Symbolic links to make: each one's path, and where it points.
    pub links: Vec<(String, String)>,
    /// Folders to make, though no file may be in them.
    pub folders: Vec<String>,
    /// Files already in the install folder some chunks can be read from
    /// rather than downloaded ([`PlanChunk::local`]): an update's earlier
    /// build.
    pub local_files: Vec<String>,
}

/// One file to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFile {
    /// Its path in the install folder, with `/` between folders.
    pub path: String,
    /// SHA-1 of its contents.
    pub sha1: [u8; 20],
    /// Its pieces, in order.
    pub parts: Vec<Part>,
    /// A program (a native Linux build's): written runnable.
    pub executable: bool,
}

/// A piece of a chunk, as part of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    /// The chunk, as an index into [`Plan::chunks`].
    pub chunk: usize,
    /// Where in the chunk's data the piece starts.
    pub offset: u32,
    /// How long it is.
    pub size: u32,
}

/// One chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlanChunk {
    /// SHA-1 of its data, where the store gives it: checked before data
    /// read from a local copy is used.
    pub sha1: Option<[u8; 20]>,
    /// Where it can be read rather than downloaded, whole: a file of
    /// [`Plan::local_files`], at this offset.
    pub local: Option<LocalCopy>,
    /// Its data's size.
    pub size: u32,
    /// How much fetching it downloads.
    pub download_size: u64,
}

/// A chunk's data in a file already in the install folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalCopy {
    /// Which of [`Plan::local_files`].
    pub file: usize,
    /// Where in it the chunk's data starts.
    pub offset: u64,
}

impl PlanFile {
    /// Its size: the sum of its pieces.
    pub fn size(&self) -> u64 {
        self.parts.iter().map(|part| u64::from(part.size)).sum()
    }
}

impl Plan {
    /// Every byte its files take.
    pub fn size(&self) -> u64 {
        self.files.iter().map(PlanFile::size).sum()
    }

    /// Every byte fetching all its chunks once downloads: those it can
    /// read from a local copy aside (if that copy turns out changed, they're
    /// downloaded after all).
    pub fn download_size(&self) -> u64 {
        let mut used = vec![false; self.chunks.len()];
        for part in self.files.iter().flat_map(|file| &file.parts) {
            used[part.chunk] = true;
        }
        self.chunks
            .iter()
            .zip(used)
            .filter(|(chunk, used)| *used && chunk.local.is_none())
            .map(|(chunk, _)| chunk.download_size)
            .sum()
    }

    /// Only the files `keep` picks, for a repair or an update.
    pub fn only(&self, keep: impl Fn(&PlanFile) -> bool) -> Plan {
        Plan {
            files: self
                .files
                .iter()
                .filter(|file| keep(file))
                .cloned()
                .collect(),
            chunks: self.chunks.clone(),
            // Made again each run, at no cost: always kept.
            links: self.links.clone(),
            folders: self.folders.clone(),
            local_files: self.local_files.clone(),
        }
    }

    /// What this build has that `new` doesn't, for removing after an
    /// update: its files and links at paths `new` has neither a file nor a
    /// link at, and its folders `new` doesn't list. What `new` still has
    /// was just written or made, and must stay.
    pub(crate) fn without(&self, new: &Plan) -> Plan {
        let kept: HashSet<&str> = new
            .files
            .iter()
            .map(|file| file.path.as_str())
            .chain(new.links.iter().map(|(path, _)| path.as_str()))
            .collect();
        Plan {
            files: self
                .files
                .iter()
                .filter(|file| !kept.contains(file.path.as_str()))
                .cloned()
                .collect(),
            chunks: self.chunks.clone(),
            links: self
                .links
                .iter()
                .filter(|(path, _)| !kept.contains(path.as_str()))
                .cloned()
                .collect(),
            folders: self
                .folders
                .iter()
                .filter(|folder| !new.folders.contains(folder))
                .cloned()
                .collect(),
            local_files: self.local_files.clone(),
        }
    }

    /// Points this plan's chunks at their copies in `old`'s files, where
    /// one holds a chunk whole: an update then reads those from the build
    /// already there rather than downloading them. Chunks are known by
    /// their hash, checked again as they're read.
    pub fn reuse(&mut self, old: &Plan) {
        let mut found: HashMap<[u8; 20], LocalCopy> = HashMap::new();
        let mut files: Vec<String> = Vec::new();
        for file in &old.files {
            let mut at = 0u64;
            let mut index = None;
            for part in &file.parts {
                if let Some(chunk) = old.chunks.get(part.chunk)
                    && part.offset == 0
                    && part.size == chunk.size
                    && let Some(sha1) = chunk.sha1
                {
                    let file = *index.get_or_insert_with(|| {
                        files.push(file.path.clone());
                        files.len() - 1
                    });
                    found.entry(sha1).or_insert(LocalCopy { file, offset: at });
                }
                at += u64::from(part.size);
            }
        }
        for chunk in &mut self.chunks {
            chunk.local = chunk.sha1.and_then(|sha1| found.get(&sha1).copied());
        }
        self.local_files = files;
    }

    /// Whether every piece names a chunk the plan has, and lies inside it,
    /// and every path stays inside the install folder.
    pub(crate) fn check(&self) -> Result<(), String> {
        for path in self.links.iter().map(|(path, _)| path).chain(&self.folders) {
            safe_path(path)?;
        }
        for file in &self.files {
            safe_path(&file.path)?;
            for part in &file.parts {
                let chunk = self
                    .chunks
                    .get(part.chunk)
                    .ok_or_else(|| format!("{} names a chunk the build lacks", file.path))?;
                if u64::from(part.offset) + u64::from(part.size) > u64::from(chunk.size) {
                    return Err(format!("{} reads past the end of a chunk", file.path));
                }
            }
        }
        Ok(())
    }
}

/// `path` under an install folder: relative, with no `..`, so a manifest
/// can't write outside it.
pub(crate) fn safe_path(path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(path);
    let fine = !path.is_empty()
        && relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if fine {
        Ok(relative.to_path_buf())
    } else {
        Err(format!(
            "the build names a file outside its folder: {path:?}"
        ))
    }
}

/// How the writer reads the chunks: for each piece in order, which fetch it
/// reads, and whether that fetch is let go after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Schedule {
    /// The chunks to fetch, in order; a chunk can appear more than once,
    /// when the memory budget let it go before a later use.
    pub(crate) fetches: Vec<usize>,
    /// For each piece of each file, in order: its fetch, and whether it's
    /// the fetch's last use.
    pub(crate) reads: Vec<(usize, bool)>,
}

/// The fetches for `files`, keeping a chunk while later pieces need it,
/// within `budget` bytes.
pub(crate) fn schedule(plan: &Plan, files: &[usize], budget: u64) -> Schedule {
    let pieces: Vec<Part> = files
        .iter()
        .flat_map(|&file| plan.files[file].parts.iter().copied())
        .collect();
    let mut uses_left = vec![0usize; plan.chunks.len()];
    for part in &pieces {
        uses_left[part.chunk] += 1;
    }
    let mut held: HashMap<usize, usize> = HashMap::new();
    let mut held_bytes = 0u64;
    let mut fetches = Vec::new();
    let mut reads = Vec::with_capacity(pieces.len());
    for part in pieces {
        let size = u64::from(plan.chunks[part.chunk].size);
        uses_left[part.chunk] -= 1;
        let fetch = match held.get(&part.chunk) {
            Some(&fetch) => fetch,
            None => {
                fetches.push(part.chunk);
                held.insert(part.chunk, fetches.len() - 1);
                held_bytes += size;
                fetches.len() - 1
            }
        };
        // Let it go once nothing needs it, or if keeping it would go over
        // the budget (it's fetched again when next needed).
        let last = uses_left[part.chunk] == 0 || held_bytes > budget;
        if last {
            held.remove(&part.chunk);
            held_bytes -= size;
        }
        reads.push((fetch, last));
    }
    Schedule { fetches, reads }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(files: &[&[(usize, u32)]]) -> Plan {
        Plan {
            files: files
                .iter()
                .enumerate()
                .map(|(i, parts)| PlanFile {
                    executable: false,
                    path: format!("f{i}"),
                    sha1: [0; 20],
                    parts: parts
                        .iter()
                        .map(|&(chunk, size)| Part {
                            chunk,
                            offset: 0,
                            size,
                        })
                        .collect(),
                })
                .collect(),
            chunks: vec![
                PlanChunk {
                    size: 100,
                    download_size: 40,
                    ..PlanChunk::default()
                };
                3
            ],
            ..Plan::default()
        }
    }

    #[test]
    fn a_shared_chunk_is_fetched_once_and_let_go_after_its_last_use() {
        let plan = plan(&[&[(0, 10), (1, 10)], &[(0, 20)], &[(2, 5)]]);
        let schedule = schedule(&plan, &[0, 1, 2], 1_000);
        assert_eq!(schedule.fetches, [0, 1, 2]);
        assert_eq!(
            schedule.reads,
            [(0, false), (1, true), (0, true), (2, true)]
        );
        assert_eq!(plan.size(), 45);
        assert_eq!(plan.download_size(), 120);
    }

    #[test]
    fn over_budget_a_chunk_is_fetched_again() {
        let plan = plan(&[&[(0, 10), (1, 10)], &[(0, 20)]]);
        // Room for two chunks: the one just used goes when a second comes,
        // and the first stays for its later use.
        let roomy = schedule(&plan, &[0, 1], 150);
        assert_eq!(roomy.fetches, [0, 1]);
        assert_eq!(roomy.reads, [(0, false), (1, true), (0, true)]);
        // No room at all: the first is let go and fetched again.
        let tight = schedule(&plan, &[0, 1], 50);
        assert_eq!(tight.fetches, [0, 1, 0]);
        assert_eq!(tight.reads, [(0, true), (1, true), (2, true)]);
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        assert!(safe_path("Bin/Game.exe").is_ok());
        for bad in ["", "/etc/passwd", "../x", "a/../../x"] {
            assert!(safe_path(bad).is_err(), "{bad}");
        }
        let mut wild = plan(&[&[(5, 1)]]);
        assert!(wild.check().is_err());
        wild.files[0].parts[0] = Part {
            chunk: 0,
            offset: 90,
            size: 20,
        };
        assert!(wild.check().is_err());
    }
}
