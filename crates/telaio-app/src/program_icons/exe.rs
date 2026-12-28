//! The icon inside an `.exe`, read from the resources of the file (the PE format) without asking
//! Windows for it.

use std::io::{Read, Seek, SeekFrom};

/// The kinds of resource: one picture, and the group that lists its sizes.
const ICON: u32 = 3;
const GROUP_ICON: u32 = 14;
/// The most entries of a folder of resources, sections of a file and bytes of a picture that make
/// sense.
const ENTRIES_MAX: u64 = 4096;
const SECTIONS_MAX: u16 = 96;
const PICTURE_MAX: u32 = 8 * 1024 * 1024;
/// The bit of an entry that leads to another folder.
const FOLDER: u32 = 1 << 31;

/// The picture of the first icon of a program closest to `pixels`, as an `.ico` file.
pub(super) fn icon(file: impl Read + Seek, pixels: u32) -> Option<Vec<u8>> {
    let mut exe = Exe::open(file)?;
    let group = exe.resource(GROUP_ICON, None)?;
    let count = usize::from(u16_at(&group, 4)?);
    let entry = (0..count)
        .filter_map(|index| group.get(6 + index * 14..20 + index * 14))
        .min_by_key(|entry| {
            // 256 does not fit in its byte, and is written as 0.
            let side = match entry[0] {
                0 => 256,
                side => u32::from(side),
            };
            let colors = u16_at(entry, 6).unwrap_or(0);
            let distance = match side >= pixels {
                true => (0, side - pixels),
                false => (1, pixels - side),
            };
            (distance, std::cmp::Reverse(colors))
        })?;
    let picture = exe.resource(ICON, Some(u32::from(u16_at(entry, 12)?)))?;
    let mut ico = vec![0, 0, 1, 0, 1, 0];
    ico.extend_from_slice(&entry[..8]);
    ico.extend_from_slice(&(picture.len() as u32).to_le_bytes());
    // Where the picture starts: after these 22 bytes.
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&picture);
    Some(ico)
}

struct Exe<F> {
    file: F,
    /// The sections: where they are in memory, how long they are and where they are in the file.
    sections: Vec<(u32, u32, u32)>,
    /// Where the resources start in the file.
    resources: u64,
}

impl<F: Read + Seek> Exe<F> {
    fn open(file: F) -> Option<Self> {
        let mut exe = Self {
            file,
            sections: Vec::new(),
            resources: 0,
        };
        let start = exe.read(0, 64)?;
        if !start.starts_with(b"MZ") {
            return None;
        }
        let header = u64::from(u32_at(&start, 60)?);
        let head = exe.read(header, 26)?;
        if !head.starts_with(b"PE\0\0") {
            return None;
        }
        let sections = u16_at(&head, 6)?.min(SECTIONS_MAX);
        let optional = u64::from(u16_at(&head, 20)?);
        // The list of tables is further in the programs of 64 bits. The resources are the third.
        let tables = match u16_at(&head, 24)? {
            0x10b => 96,
            0x20b => 112,
            _ => return None,
        };
        let table = exe.read(header + 24 + tables + 16, 4)?;
        for index in 0..u64::from(sections) {
            let section = exe.read(header + 24 + optional + index * 40, 40)?;
            let place = u32_at(&section, 12)?;
            exe.sections
                .push((place, u32_at(&section, 16)?, u32_at(&section, 20)?));
        }
        exe.resources = match u32_at(&table, 0)? {
            0 => return None,
            place => exe.in_file(place)?,
        };
        Some(exe)
    }

    fn read(&mut self, at: u64, length: usize) -> Option<Vec<u8>> {
        let mut bytes = vec![0; length];
        self.file.seek(SeekFrom::Start(at)).ok()?;
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Where something in memory is in the file.
    fn in_file(&self, place: u32) -> Option<u64> {
        self.sections.iter().find_map(|(start, length, at)| {
            let inside = place.checked_sub(*start).filter(|inside| inside < length)?;
            Some(u64::from(*at) + u64::from(inside))
        })
    }

    /// A resource of a kind, the first one without an `id`. They are in folders of three levels:
    /// the kind, the id and the language.
    fn resource(&mut self, kind: u32, id: Option<u32>) -> Option<Vec<u8>> {
        let ids = self.entry(0, Some(kind))?;
        let languages = self.entry(ids & !FOLDER, id)?;
        let data = self.entry(languages & !FOLDER, None)?;
        if ids & languages & FOLDER == 0 || data & FOLDER != 0 {
            return None;
        }
        let data = self.read(self.resources + u64::from(data), 8)?;
        let length = u32_at(&data, 4).filter(|length| *length <= PICTURE_MAX)?;
        let at = self.in_file(u32_at(&data, 0)?)?;
        self.read(at, length as usize)
    }

    /// Where the entry `id` of a folder leads, or its first one.
    fn entry(&mut self, folder: u32, id: Option<u32>) -> Option<u32> {
        let at = self.resources + u64::from(folder);
        let head = self.read(at, 16)?;
        let count = u64::from(u16_at(&head, 12)?) + u64::from(u16_at(&head, 14)?);
        let entries = self.read(at + 16, count.min(ENTRIES_MAX) as usize * 8)?;
        entries
            .as_chunks::<8>()
            .0
            .iter()
            .find(|entry| id.is_none_or(|id| u32_at(&entry[..], 0) == Some(id)))
            .and_then(|entry| u32_at(&entry[..], 4))
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::Cursor;

    use pretty_assertions::assert_eq;

    use super::*;

    const HEADER: usize = 64;
    const SECTION: usize = 0x200;
    const PLACE: u32 = 0x1000;

    /// A program of 64 bits with one group of icons, of 16, 48 and 256 pixels.
    fn program() -> Vec<u8> {
        let mut rsrc: Vec<u8> = Vec::new();
        let folder = |entries: &[(u32, u32)]| {
            let mut bytes = vec![0; 14];
            bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            for (id, to) in entries {
                bytes.extend_from_slice(&id.to_le_bytes());
                bytes.extend_from_slice(&to.to_le_bytes());
            }
            bytes
        };
        // root 0..32, icons 32..72, group 72..96, languages 96..192, data 192..256, then the bytes.
        rsrc.extend(folder(&[(ICON, FOLDER | 32), (GROUP_ICON, FOLDER | 72)]));
        rsrc.extend(folder(&[
            (1, FOLDER | 96),
            (2, FOLDER | 120),
            (3, FOLDER | 144),
        ]));
        rsrc.extend(folder(&[(7, FOLDER | 168)]));
        for index in 0..4 {
            rsrc.extend(folder(&[(1033, 192 + index * 16)]));
        }
        let mut group = vec![0, 0, 1, 0, 3, 0];
        for (side, id) in [(16u8, 1u16), (48, 2), (0, 3)] {
            group.extend_from_slice(&[side, side, 0, 0, 1, 0, 32, 0, 4, 0, 0, 0]);
            group.extend_from_slice(&id.to_le_bytes());
        }
        let blobs = [b"tiny".to_vec(), b"some".to_vec(), b"huge".to_vec(), group];
        let mut at = PLACE + 256;
        for blob in &blobs {
            rsrc.extend_from_slice(&at.to_le_bytes());
            rsrc.extend_from_slice(&(blob.len() as u32).to_le_bytes());
            rsrc.extend_from_slice(&[0; 8]);
            at += blob.len() as u32;
        }
        rsrc.extend(blobs.concat());

        let mut exe = vec![0; SECTION];
        exe[..2].copy_from_slice(b"MZ");
        exe[60] = HEADER as u8;
        exe[HEADER..HEADER + 4].copy_from_slice(b"PE\0\0");
        exe[HEADER + 6] = 1;
        exe[HEADER + 20] = 240;
        exe[HEADER + 24..HEADER + 26].copy_from_slice(&0x20bu16.to_le_bytes());
        let table = HEADER + 24 + 112 + 16;
        exe[table..table + 4].copy_from_slice(&PLACE.to_le_bytes());
        let section = HEADER + 24 + 240;
        exe[section + 12..section + 16].copy_from_slice(&PLACE.to_le_bytes());
        exe[section + 16..section + 20].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
        exe[section + 20..section + 24].copy_from_slice(&(SECTION as u32).to_le_bytes());
        exe.extend(rsrc);
        exe
    }

    #[test]
    fn the_picture_closest_to_the_size_is_taken() {
        let picture = |pixels| {
            let ico = icon(Cursor::new(program()), pixels).unwrap();
            assert_eq!(ico[..6], [0, 0, 1, 0, 1, 0]);
            assert_eq!(u32_at(&ico, 14), Some(4));
            String::from_utf8(ico[22..].to_vec()).unwrap()
        };
        assert_eq!(picture(16), "tiny");
        assert_eq!(picture(20), "some");
        assert_eq!(picture(64), "huge");
        assert_eq!(picture(512), "huge");
    }

    #[test]
    fn a_broken_file_gives_no_icon() {
        let whole = program();
        assert!(icon(Cursor::new(b"#!/bin/sh"), 16).is_none());
        // Cut anywhere, or with any byte changed, it never fails in another way.
        for length in 0..whole.len() {
            assert!(icon(Cursor::new(&whole[..length]), 512).is_none());
        }
        for index in 0..whole.len() {
            let mut broken = whole.clone();
            broken[index] = 0xff;
            let _ = icon(Cursor::new(broken), 16);
        }
    }
}
