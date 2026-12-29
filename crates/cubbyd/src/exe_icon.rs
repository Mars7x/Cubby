//! A Windows program's own icon, read from inside it, for its game's
//! launcher in the app grid (decision 0025): the largest image of its first
//! icon, as a PNG.
//!
//! A program keeps its icons as resources: a group (`RT_GROUP_ICON`) lists
//! the sizes, each image (`RT_ICON`) is a PNG or a bitmap. Only the little
//! of the PE format that reaches them is read here, and the image itself
//! is decoded in Skaera's sandboxed workers: a program is anything a game
//! ships, so its icon is untrusted.

use std::io::Cursor;
use std::path::Path;

/// Resource types.
const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
/// The largest icon kept: the portal takes at most 512 pixels a side.
const LARGEST: u32 = 512;
/// The smallest worth showing: below this, the cover stands in.
pub(crate) const SMALLEST: u32 = 48;
/// Programs larger than this aren't read whole for their icon.
const READ_AT_MOST: u64 = 1 << 30;

/// The program at `path`'s largest icon as a PNG, and its size in pixels.
pub(crate) fn icon_png(path: &Path) -> Option<(Vec<u8>, u32)> {
    if std::fs::metadata(path).ok()?.len() > READ_AT_MOST {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let image = crate::util::decode_untrusted(
        path,
        &largest_icon(&bytes)?,
        skaera_decode::DecodeTarget::Fit {
            width: LARGEST,
            height: LARGEST,
            cover: false,
        },
    )?;
    let size = image.width().min(image.height());
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some((png, size))
}

/// The largest image of the first icon in the PE file `bytes`, encoded: a
/// PNG, or an `.ico` around a bitmap.
fn largest_icon(bytes: &[u8]) -> Option<Vec<u8>> {
    let resources = Resources::read(bytes)?;
    let group = resources.first(RT_GROUP_ICON)?;
    let (entry, id) = best_in_group(group)?;
    let data = resources.by_id(RT_ICON, id)?;
    encoded(entry, data)
}

/// The group's largest image: its directory entry (14 bytes), and its id.
fn best_in_group(group: &[u8]) -> Option<(&[u8], u32)> {
    let count = usize::from(u16_at(group, 4)?);
    (0..count)
        .filter_map(|at| group.get(6 + at * 14..6 + at * 14 + 14))
        .max_by_key(|entry| {
            // A width of 0 means 256.
            let width = match entry[0] {
                0 => 256,
                width => u32::from(width),
            };
            (width, u16::from_le_bytes([entry[6], entry[7]]))
        })
        .map(|entry| (entry, u32::from(u16::from_le_bytes([entry[12], entry[13]]))))
}

/// One icon image, ready to decode: a PNG as it is, a bitmap inside a
/// one-image `.ico` made around it from its group's entry.
fn encoded(entry: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(b"\x89PNG") {
        return Some(data.to_vec());
    }
    let mut ico = Vec::with_capacity(22 + data.len());
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    // Width to bit count as the group has them, then the size and where
    // the image starts.
    ico.extend_from_slice(&entry[..8]);
    ico.extend_from_slice(&u32::try_from(data.len()).ok()?.to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(data);
    Some(ico)
}

/// A PE file's resources.
struct Resources<'a> {
    bytes: &'a [u8],
    /// Where the resource section starts in the file, and at which address.
    file_at: usize,
    address: u32,
    /// The size of the section in the file.
    size: usize,
}

impl<'a> Resources<'a> {
    fn read(bytes: &'a [u8]) -> Option<Self> {
        if bytes.get(..2)? != b"MZ" {
            return None;
        }
        let pe = usize::try_from(u32_at(bytes, 0x3c)?).ok()?;
        if bytes.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let coff = pe + 4;
        let sections = usize::from(u16_at(bytes, coff + 2)?);
        let optional = coff + 20;
        let optional_size = usize::from(u16_at(bytes, coff + 16)?);
        // The data directories follow the fixed part, longer in PE32+.
        let directories = match u16_at(bytes, optional)? {
            0x10b => optional + 96,
            0x20b => optional + 112,
            _ => return None,
        };
        let address = u32_at(bytes, directories + 2 * 8)?;
        if address == 0 {
            return None;
        }
        let table = optional + optional_size;
        (0..sections).find_map(|at| {
            let section = table + at * 40;
            let virtual_address = u32_at(bytes, section + 12)?;
            let virtual_size = u32_at(bytes, section + 8)?;
            let raw_size = u32_at(bytes, section + 16)?;
            let raw_at = u32_at(bytes, section + 20)?;
            let end = virtual_address.checked_add(virtual_size.max(raw_size))?;
            if address < virtual_address || address >= end {
                return None;
            }
            let into = address - virtual_address;
            Some(Resources {
                bytes,
                file_at: usize::try_from(raw_at.checked_add(into)?).ok()?,
                address,
                size: usize::try_from(raw_size.checked_sub(into)?).ok()?,
            })
        })
    }

    /// The section's bytes from `offset` (from its start).
    fn at(&self, offset: usize) -> Option<&'a [u8]> {
        let end = self.file_at.checked_add(self.size)?.min(self.bytes.len());
        self.bytes.get(self.file_at.checked_add(offset)?..end)
    }

    /// The entries of the directory at `offset`: each one's id (`None` if
    /// named) and its target (a directory's offset with the top bit set).
    fn entries(&self, offset: usize) -> Vec<(Option<u32>, u32)> {
        let Some(directory) = self.at(offset) else {
            return Vec::new();
        };
        let named = usize::from(u16_at(directory, 12).unwrap_or(0));
        let ids = usize::from(u16_at(directory, 14).unwrap_or(0));
        (0..named + ids)
            .filter_map(|at| {
                let name = u32_at(directory, 16 + at * 8)?;
                let target = u32_at(directory, 20 + at * 8)?;
                Some(((name & 0x8000_0000 == 0).then_some(name), target))
            })
            .collect()
    }

    /// The data of the first language of `target` (a directory, or the data
    /// itself).
    fn data(&self, target: u32) -> Option<&'a [u8]> {
        let mut target = target;
        // Type and name have already been selected. Only a language
        // directory may remain before the data itself.
        if target & 0x8000_0000 != 0 {
            target = self.entries((target & 0x7fff_ffff) as usize).first()?.1;
        }
        if target & 0x8000_0000 != 0 {
            return None;
        }
        let entry = self.at(target as usize)?;
        let address = u32_at(entry, 0)?;
        let size = usize::try_from(u32_at(entry, 4)?).ok()?;
        let offset = usize::try_from(address.checked_sub(self.address)?).ok()?;
        self.at(offset)?.get(..size)
    }

    /// The resources of `kind` as listed.
    fn of(&self, kind: u32) -> Vec<(Option<u32>, u32)> {
        self.entries(0)
            .into_iter()
            .find(|(id, _)| *id == Some(kind))
            .map(|(_, target)| self.entries((target & 0x7fff_ffff) as usize))
            .unwrap_or_default()
    }

    /// The first resource of `kind`.
    fn first(&self, kind: u32) -> Option<&'a [u8]> {
        self.data(self.of(kind).first()?.1)
    }

    /// The resource of `kind` numbered `id`.
    fn by_id(&self, kind: u32, id: u32) -> Option<&'a [u8]> {
        let (_, target) = self.of(kind).into_iter().find(|(at, _)| *at == Some(id))?;
        self.data(target)
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera_decode::DecodeTarget;

    fn put16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// A PNG of `size` pixels a side.
    fn png(size: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(size, size, image::Rgba([20, 160, 150, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    /// A PE32+ file with one section of resources: an icon group listing a
    /// 32 and a 256 pixel image, each a PNG.
    fn program() -> Vec<u8> {
        const SECTION_AT: usize = 0x200;
        const ADDRESS: u32 = 0x1000;
        let small = png(32);
        let large = png(256);
        // The tree: root, then a directory per type, then per id, then a
        // data entry each; the data after.
        let mut tree = vec![0u8; 0x400];
        let directory = |tree: &mut Vec<u8>, at: usize, entries: &[(u32, u32)]| {
            put16(tree, at + 14, entries.len() as u16);
            for (n, (id, target)) in entries.iter().enumerate() {
                put32(tree, at + 16 + n * 8, *id);
                put32(tree, at + 20 + n * 8, *target);
            }
        };
        let sub = 0x8000_0000;
        directory(
            &mut tree,
            0,
            &[(RT_ICON, sub | 0x30), (RT_GROUP_ICON, sub | 0x60)],
        );
        directory(&mut tree, 0x30, &[(1, 0x100), (2, 0x110)]);
        directory(&mut tree, 0x60, &[(1, 0x120)]);
        let mut data_at = 0x200usize;
        let mut datum = |tree: &mut Vec<u8>, entry: usize, bytes: &[u8]| {
            put32(tree, entry, ADDRESS + data_at as u32);
            put32(tree, entry + 4, bytes.len() as u32);
            if tree.len() < data_at + bytes.len() {
                tree.resize(data_at + bytes.len(), 0);
            }
            tree[data_at..data_at + bytes.len()].copy_from_slice(bytes);
            data_at += bytes.len().next_multiple_of(8);
        };
        datum(&mut tree, 0x100, &small);
        datum(&mut tree, 0x110, &large);
        let mut group = vec![0u8; 6 + 2 * 14];
        put16(&mut group, 2, 1);
        put16(&mut group, 4, 2);
        for (n, (width, id)) in [(32u8, 1u16), (0, 2)].into_iter().enumerate() {
            group[6 + n * 14] = width;
            group[6 + n * 14 + 1] = width;
            put16(&mut group, 6 + n * 14 + 6, 32);
            put16(&mut group, 6 + n * 14 + 12, id);
        }
        datum(&mut tree, 0x120, &group);

        let mut file = vec![0u8; SECTION_AT];
        file[..2].copy_from_slice(b"MZ");
        put32(&mut file, 0x3c, 0x40);
        file[0x40..0x44].copy_from_slice(b"PE\0\0");
        let coff = 0x44;
        put16(&mut file, coff + 2, 1);
        put16(&mut file, coff + 16, 240);
        let optional = coff + 20;
        put16(&mut file, optional, 0x20b);
        put32(&mut file, optional + 112 + 16, ADDRESS);
        put32(&mut file, optional + 112 + 20, tree.len() as u32);
        let section = optional + 240;
        put32(&mut file, section + 8, tree.len() as u32);
        put32(&mut file, section + 12, ADDRESS);
        put32(&mut file, section + 16, tree.len() as u32);
        put32(&mut file, section + 20, SECTION_AT as u32);
        file.extend_from_slice(&tree);
        file
    }

    #[test]
    fn the_largest_image_of_a_program_s_icon_is_its_icon() {
        let icon = largest_icon(&program()).unwrap();
        let icon =
            crate::util::decode_untrusted(Path::new("game.exe"), &icon, DecodeTarget::Scale(1.))
                .unwrap();
        assert_eq!((icon.width(), icon.height()), (256, 256));
        // Its colours come back in RGBA, as the PNG is written.
        assert_eq!(icon.to_rgba8().get_pixel(0, 0).0, [20, 160, 150, 255]);
    }

    #[test]
    fn what_isn_t_a_program_has_no_icon() {
        assert!(largest_icon(b"MZ not really").is_none());
        assert!(largest_icon(&[]).is_none());
        let mut no_resources = program();
        // Its resource directory's address cleared.
        let at = 0x44 + 20 + 112 + 16;
        no_resources[at..at + 4].fill(0);
        assert!(largest_icon(&no_resources).is_none());
    }

    #[test]
    fn a_bitmap_image_is_read_through_an_ico_around_it() {
        // A 2×2 32-bit bitmap as icons hold them: its header gives twice
        // the height (the mask's rows follow the colours').
        let mut dib = vec![0u8; 40];
        put32(&mut dib, 0, 40);
        put32(&mut dib, 4, 2);
        put32(&mut dib, 8, 4);
        put16(&mut dib, 12, 1);
        put16(&mut dib, 14, 32);
        dib.extend(std::iter::repeat_n([10u8, 20, 30, 255], 4).flatten());
        // The mask: a row of 4 bytes each.
        dib.extend([0u8; 8]);
        let mut entry = vec![0u8; 14];
        entry[0] = 2;
        entry[1] = 2;
        put16(&mut entry, 4, 1);
        put16(&mut entry, 6, 32);
        let ico = encoded(&entry, &dib).unwrap();
        let image =
            crate::util::decode_untrusted(Path::new("game.exe"), &ico, DecodeTarget::Scale(1.))
                .unwrap();
        assert_eq!((image.width(), image.height()), (2, 2));
        // A bitmap's pixels are BGRA: blue 10, green 20, red 30.
        assert_eq!(image.to_rgba8().get_pixel(0, 0).0, [30, 20, 10, 255]);
    }
}
