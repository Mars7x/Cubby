//! The drives a game could install to, and what installing it takes
//! (`Request::InstallOptions`).
//!
//! The drives are the home folder's, then every writable drive mounted
//! where the desktop mounts them (`/run/media`, `/media`, `/mnt`,
//! `/var/mnt`), each once however often it's mounted. System mounts, and a
//! container's view of the host (`/run/host`), aren't offered.

use crate::Service;
use skiff_core::{ByteCount, GameId, JobState};
use skiff_proto::{Drive, Error, ErrorKind, InstallOptions, Response};
use std::path::{Path, PathBuf};

/// Where the desktop mounts drives the user plugs in or adds. On Fedora's
/// atomic desktops `/mnt` is a link to `/var/mnt`: the manifest's `/mnt`
/// brings it into the sandbox, where its drives show at `/var/mnt`.
const MOUNT_PLACES: [&str; 4] = ["/run/media/", "/media/", "/mnt/", "/var/mnt/"];
/// File systems games can live on.
const REAL: [&str; 9] = [
    "btrfs", "ext4", "ext3", "xfs", "f2fs", "ntfs3", "ntfs", "exfat", "fuseblk",
];

/// One line of `/proc/self/mountinfo`, the parts used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mount {
    pub(crate) point: PathBuf,
    pub(crate) kind: String,
    pub(crate) source: String,
    pub(crate) read_only: bool,
}

/// Reads `/proc/self/mountinfo`'s lines: the mount point is the fifth
/// field, its options the sixth; after a lone `-` come the file system and
/// the source. Spaces in names are written `\040`.
pub(crate) fn mounts(table: &str) -> Vec<Mount> {
    table
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(' ').collect();
            let dash = fields.iter().position(|field| *field == "-")?;
            Some(Mount {
                point: PathBuf::from(unescape(fields.get(4)?)),
                read_only: fields.get(5)?.split(',').any(|option| option == "ro"),
                kind: (*fields.get(dash + 1)?).to_owned(),
                source: unescape(fields.get(dash + 2)?),
            })
        })
        .collect()
}

/// `\040`-style escapes back to their characters.
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && let Ok(code) = u8::from_str_radix(&text[i + 1..i + 4], 8)
        {
            out.push(code);
            i += 4;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The mount holding `path`: the one whose point is its longest prefix.
fn mount_of<'a>(mounts: &'a [Mount], path: &Path) -> Option<&'a Mount> {
    mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())
}

/// The drives to offer, before their sizes: the home folder's first, then
/// each drive mounted where the desktop mounts them, by mount point, each
/// source once.
pub(crate) fn candidates(mounts: &[Mount], home: &Path) -> Vec<Mount> {
    let mut chosen: Vec<Mount> = Vec::new();
    if let Some(home_mount) = mount_of(mounts, home) {
        chosen.push(Mount {
            point: home.to_owned(),
            ..home_mount.clone()
        });
    }
    let mut others: Vec<&Mount> = mounts
        .iter()
        .filter(|mount| {
            let point = mount.point.to_string_lossy();
            MOUNT_PLACES.iter().any(|place| point.starts_with(place))
                && REAL.contains(&mount.kind.as_str())
                && !mount.read_only
        })
        .collect();
    // The desktop's own place first (`/run/media`), so a drive also
    // mounted elsewhere is offered where the file manager shows it.
    let place = |mount: &Mount| {
        let point = mount.point.to_string_lossy().into_owned();
        MOUNT_PLACES
            .iter()
            .position(|place| point.starts_with(place))
            .unwrap_or(MOUNT_PLACES.len())
    };
    others.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| a.point.cmp(&b.point)));
    for mount in others {
        if !chosen.iter().any(|held| held.source == mount.source) {
            chosen.push(mount.clone());
        }
    }
    chosen
}

impl Service {
    /// Where `game` could install (`Request::InstallOptions`): from this
    /// computer alone, so it answers at once.
    pub(crate) fn install_options(&self, game: &GameId) -> Result<Response, Error> {
        if !self.library().contains(game) {
            return Err(crate::service::unknown(game));
        }
        // The default build's: the first system the game has.
        let platform = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.platforms.first().copied())
            .unwrap_or(skiff_core::Platform::Windows);
        let sizes = crate::services::installs(game.source())
            .ok()
            .and_then(|installs| installs.known_sizes(self, game, platform));
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| Error::new(ErrorKind::Internal, "HOME isn't set"))?;
        // Games go in Skiff's own data folder unless the user chose
        // elsewhere (decision 0024): in the Flatpak, that's the app's own.
        let own = self
            .folders()
            .map(crate::Folders::games)
            .ok_or_else(|| Error::new(ErrorKind::Internal, "this service has no data folder"))?;
        let root = self
            .preferences()
            .get()
            .install_folder
            .clone()
            .unwrap_or_else(|| own.clone());
        let table = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        let mounts = mounts(&table);
        let root_source = mount_of(&mounts, &existing(&root)).map(|mount| mount.source.clone());
        let mut drives = Vec::new();
        let mut chosen = None;
        for (index, mount) in candidates(&mounts, &home).into_iter().enumerate() {
            let is_home = index == 0;
            let Ok(stats) = rustix::fs::statvfs(&mount.point) else {
                continue;
            };
            if !is_home && rustix::fs::access(&mount.point, rustix::fs::Access::WRITE_OK).is_err() {
                continue;
            }
            let holds_root = root_source.as_deref() == Some(mount.source.as_str());
            if holds_root && chosen.is_none() {
                chosen = Some(drives.len());
            }
            drives.push(Drive {
                name: if is_home {
                    "Home".to_owned()
                } else {
                    mount.point.file_name().map_or_else(
                        || mount.point.display().to_string(),
                        |name| name.to_string_lossy().into_owned(),
                    )
                },
                hint: if is_home {
                    "Your home folder".to_owned()
                } else {
                    mount.point.display().to_string()
                },
                root: if holds_root {
                    root.clone()
                } else if is_home {
                    own.clone()
                } else {
                    mount.point.join("Skiff")
                },
                total: ByteCount(stats.f_blocks.saturating_mul(stats.f_frsize)),
                free: ByteCount(stats.f_bavail.saturating_mul(stats.f_frsize)),
                mount: mount.point,
            });
        }
        let after = {
            let jobs = self.jobs();
            jobs.list()
                .iter()
                .find(|job| matches!(job.state, JobState::Running { .. }))
                .and_then(|job| job.kind.game().cloned())
        }
        .and_then(|running| {
            self.library()
                .get(&running)
                .map(|entry| entry.game.title.clone())
        });
        Ok(Response::InstallOptions(InstallOptions {
            download: sizes.as_ref().map(|sizes| ByteCount(sizes.download)),
            size: sizes.as_ref().map(|sizes| ByteCount(sizes.size)),
            parts: sizes
                .map(|sizes| sizes.parts)
                .unwrap_or_default()
                .into_iter()
                .filter(worth_offering)
                .collect(),
            drives,
            chosen,
            after,
        }))
    }
}

impl Service {
    /// What installing `game` takes (`Request::InstallSizes`), as its
    /// service measures it, less what's not worth offering.
    pub(crate) fn install_sizes(
        &self,
        game: &GameId,
        platform: skiff_core::Platform,
    ) -> Result<Response, Error> {
        let sizes =
            crate::services::installs(game.source())?.install_sizes(self, game, platform)?;
        Ok(Response::InstallSizes {
            download: ByteCount(sizes.download),
            size: ByteCount(sizes.size),
            parts: sizes.parts.into_iter().filter(worth_offering).collect(),
        })
    }
}

/// An optional part that adds less than this has nothing behind it to
/// offer: Fortnite's "High Quality Assets" names only a placeholder (50
/// bytes), its files having moved into the base game. It isn't shown.
const NOTHING_BELOW: u64 = 1024 * 1024;

/// Whether an optional part is worth offering: it adds something, or Epic
/// has it chosen anyway (so its files go with the game regardless).
fn worth_offering(part: &skiff_proto::OptionalPart) -> bool {
    part.dlc || part.default || part.size.0 >= NOTHING_BELOW
}

/// `path`, or its nearest parent that exists: on the same drive.
fn existing(path: &Path) -> PathBuf {
    path.ancestors()
        .find(|ancestor| ancestor.exists())
        .unwrap_or(Path::new("/"))
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "\
24 1 0:21 / / rw,relatime shared:1 - btrfs /dev/mapper/root rw
30 24 0:21 /home /var/home rw,relatime shared:2 - btrfs /dev/mapper/root rw
40 24 0:30 / /run/media/me/games rw,nosuid shared:3 - ext4 /dev/mapper/games rw
41 24 0:31 / /run/media/me/My\\040Stuff rw shared:4 - exfat /dev/sdb1 rw
42 24 0:32 / /run/media/me/cdrom ro shared:5 - iso9660 /dev/sr0 ro
43 24 0:30 / /mnt/games-again rw shared:6 - ext4 /dev/mapper/games rw
44 24 0:33 / /run/host/run/media/me/games rw shared:7 - ext4 /dev/mapper/games rw
45 24 0:34 / /media/readonly ro,relatime shared:8 - ext4 /dev/sdc1 ro
46 24 0:35 / /boot rw shared:9 - ext4 /dev/nvme0n1p2 rw
";

    #[test]
    fn only_parts_that_add_something_are_offered() {
        let part = |size: u64, default: bool, dlc: bool| skiff_proto::OptionalPart {
            id: "HQ".into(),
            title: "High Quality".into(),
            description: String::new(),
            default,
            download: ByteCount(size),
            size: ByteCount(size),
            dlc,
            installable: true,
        };
        assert!(!worth_offering(&part(400, false, false)));
        assert!(worth_offering(&part(NOTHING_BELOW, false, false)));
        assert!(worth_offering(&part(50, true, false)), "chosen anyway");
        assert!(worth_offering(&part(0, false, true)), "a DLC");
    }

    #[test]
    fn the_mount_table_reads() {
        let all = mounts(TABLE);
        assert_eq!(all.len(), 9);
        assert_eq!(all[3].point, PathBuf::from("/run/media/me/My Stuff"));
        assert_eq!(all[3].kind, "exfat");
        assert!(all[4].read_only);
    }

    #[test]
    fn home_comes_first_then_each_drive_once() {
        let all = mounts(TABLE);
        let drives = candidates(&all, Path::new("/var/home/me"));
        let points: Vec<&Path> = drives.iter().map(|mount| mount.point.as_path()).collect();
        assert_eq!(
            points,
            [
                Path::new("/var/home/me"),
                Path::new("/run/media/me/My Stuff"),
                Path::new("/run/media/me/games"),
            ]
        );
    }
}
