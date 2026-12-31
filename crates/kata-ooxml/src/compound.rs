//! Compound files (OLE2): the containers of Word 97 documents and of protected files.

use std::collections::BTreeMap;

use crate::OoxmlError;

const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const FATSECT: u32 = 0xFFFF_FFFD;
const DIFSECT: u32 = 0xFFFF_FFFC;

pub fn is_compound(bytes: &[u8]) -> bool {
    bytes.len() >= 512 && bytes[..8] == MAGIC
}

/// All streams of a compound file by their name, whatever folder they are in. If there are several of
/// a name, it is the one closest to the top: a file can hold others of its own kind.
pub fn read_streams(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, OoxmlError> {
    if !is_compound(bytes) {
        return Err(OoxmlError::Compound("not a compound file".into()));
    }
    let sector_shift = read_u16(bytes, 30).unwrap_or(9);
    if !(9..=12).contains(&sector_shift) {
        return Err(OoxmlError::Compound(format!(
            "unsupported OLE2 sector shift {sector_shift}"
        )));
    }
    let sector_size = 1_usize << sector_shift;
    let mini_sector_shift = read_u16(bytes, 32).unwrap_or(6);
    let mini_sector_size = 1_usize << mini_sector_shift.clamp(4, 9);
    let dir_first_sect = read_u32(bytes, 48).unwrap_or(ENDOFCHAIN);
    let mini_cutoff = read_u32(bytes, 56).unwrap_or(4096) as usize;
    let mini_fat_first = read_u32(bytes, 60).unwrap_or(ENDOFCHAIN);
    let difat_first = read_u32(bytes, 68).unwrap_or(ENDOFCHAIN);
    let difat_count = read_u32(bytes, 72).unwrap_or(0) as usize;

    // 1. Collect FAT sector indices from header DIFAT (109 entries) + extra DIFAT chain
    let mut fat_sectors: Vec<u32> = Vec::new();
    for i in 0..109 {
        let s = read_u32(bytes, 76 + i * 4).unwrap_or(FREESECT);
        if s < DIFSECT {
            fat_sectors.push(s);
        }
    }
    let mut cur_difat = difat_first;
    let mut difat_steps = 0_usize;
    while cur_difat < DIFSECT && difat_steps < difat_count.min(65536) {
        let Some(sec) = sector_slice(bytes, cur_difat, sector_size) else {
            break;
        };
        let entries = sector_size / 4;
        for i in 0..entries.saturating_sub(1) {
            let s = read_u32(sec, i * 4).unwrap_or(FREESECT);
            if s < DIFSECT {
                fat_sectors.push(s);
            }
        }
        cur_difat = read_u32(sec, (entries - 1) * 4).unwrap_or(ENDOFCHAIN);
        difat_steps += 1;
    }

    // 2. Build full FAT table
    let mut fat: Vec<u32> = Vec::with_capacity(fat_sectors.len() * (sector_size / 4));
    for &fs in &fat_sectors {
        if let Some(sec) = sector_slice(bytes, fs, sector_size) {
            for chunk in sec.as_chunks::<4>().0 {
                fat.push(u32::from_le_bytes(*chunk));
            }
        }
    }

    // 3. Read Directory stream (128-byte entries)
    let dir_bytes = read_fat_chain(bytes, &fat, dir_first_sect, sector_size, None);
    let mut root_mini_start = ENDOFCHAIN;
    let mut root_mini_size = 0_usize;
    let mut entries: Vec<(String, usize, u32, usize)> = Vec::new();
    let depths = depths(dir_bytes.as_chunks::<128>().0);

    for (n, entry) in dir_bytes.as_chunks::<128>().0.iter().enumerate() {
        let obj_type = entry[66];
        if obj_type == 0 {
            continue;
        }
        let name_len = (read_u16(entry, 64).unwrap_or(0) as usize).min(64);
        let mut utf16 = Vec::new();
        for pair in entry[..name_len].as_chunks::<2>().0 {
            let u = u16::from_le_bytes(*pair);
            if u != 0 {
                utf16.push(u);
            }
        }
        let name = String::from_utf16_lossy(&utf16);
        let start_sect = read_u32(entry, 116).unwrap_or(ENDOFCHAIN);
        let size = read_u32(entry, 120).unwrap_or(0) as usize;
        if obj_type == 5 {
            // Root Storage holds the Mini Stream
            root_mini_start = start_sect;
            root_mini_size = size;
        } else if obj_type == 2 {
            // Regular Stream
            entries.push((name, depths[n], start_sect, size));
        }
    }

    // 4. Read MiniFAT & MiniStream if needed
    let mini_fat_bytes = if mini_fat_first < DIFSECT {
        read_fat_chain(bytes, &fat, mini_fat_first, sector_size, None)
    } else {
        Vec::new()
    };
    let mini_fat: Vec<u32> = mini_fat_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    let mini_stream = if root_mini_start < DIFSECT && root_mini_size > 0 {
        read_fat_chain(
            bytes,
            &fat,
            root_mini_start,
            sector_size,
            Some(root_mini_size),
        )
    } else {
        Vec::new()
    };

    // 5. Extract all named streams
    let mut out = BTreeMap::new();
    entries.sort_by_key(|e| std::cmp::Reverse(e.1));
    for (name, _, start_sect, size) in entries {
        let data = if size == 0 || start_sect >= DIFSECT {
            Vec::new()
        } else if size < mini_cutoff && !mini_stream.is_empty() && !mini_fat.is_empty() {
            read_mini_chain(&mini_stream, &mini_fat, start_sect, mini_sector_size, size)
        } else {
            read_fat_chain(bytes, &fat, start_sect, sector_size, Some(size))
        };
        out.insert(name, data);
    }

    Ok(out)
}

/// In how many folders each entry of the directory is. Entries that no folder names are the deepest.
fn depths(entries: &[[u8; 128]]) -> Vec<usize> {
    let mut out = vec![usize::MAX; entries.len()];
    let mut rest = vec![(0, 0)];
    while let Some((n, depth)) = rest.pop() {
        let Some(entry) = entries.get(n).filter(|_| out[n] == usize::MAX) else {
            continue;
        };
        out[n] = depth;
        // Neighbors before and after, and the first one inside
        for (at, deeper) in [(68, 0), (72, 0), (76, 1)] {
            if let Some(next) = read_u32(entry, at) {
                rest.push((next as usize, depth + deeper));
            }
        }
    }
    out
}

fn sector_slice(bytes: &[u8], sect: u32, sector_size: usize) -> Option<&[u8]> {
    let start = 512_usize.checked_add((sect as usize).checked_mul(sector_size)?)?;
    let end = start.checked_add(sector_size)?;
    bytes.get(start..end)
}

fn read_fat_chain(
    bytes: &[u8],
    fat: &[u32],
    first: u32,
    sector_size: usize,
    limit: Option<usize>,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cur = first;
    let max_hops = fat.len().max(1);
    let mut hops = 0_usize;
    while cur < DIFSECT && hops < max_hops {
        let Some(sec) = sector_slice(bytes, cur, sector_size) else {
            break;
        };
        out.extend_from_slice(sec);
        if let Some(lim) = limit
            && out.len() >= lim
        {
            out.truncate(lim);
            break;
        }
        cur = fat.get(cur as usize).copied().unwrap_or(ENDOFCHAIN);
        hops += 1;
    }
    if let Some(lim) = limit {
        out.truncate(lim);
    }
    out
}

fn read_mini_chain(
    mini_stream: &[u8],
    mini_fat: &[u32],
    first: u32,
    mini_sector_size: usize,
    limit: usize,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(limit);
    let mut cur = first;
    let max_hops = mini_fat.len().max(1);
    let mut hops = 0_usize;
    while cur < DIFSECT && hops < max_hops && out.len() < limit {
        let start = (cur as usize).saturating_mul(mini_sector_size);
        let end = (start + mini_sector_size).min(mini_stream.len());
        if start >= mini_stream.len() {
            break;
        }
        out.extend_from_slice(&mini_stream[start..end]);
        cur = mini_fat.get(cur as usize).copied().unwrap_or(ENDOFCHAIN);
        hops += 1;
    }
    out.truncate(limit);
    out
}

fn read_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// A stream or folder of a file that is written.
pub(crate) struct Entry<'a> {
    pub name: &'a str,
    /// Folders have no data.
    pub data: Option<&'a [u8]>,
    /// Neighbours before and after it in the same folder, and the first entry inside, by number.
    pub links: [Option<u32>; 3],
}

/// Writes a compound file. The first entry is the root.
pub(crate) fn write_file(entries: &[Entry<'_>]) -> Vec<u8> {
    const SECTOR: usize = 512;
    const MINI: usize = 64;
    const SMALL: usize = 4096;
    let sectors = |len: usize, size: usize| len.div_ceil(size);
    let mut mini_stream: Vec<u8> = Vec::new();
    let mut mini_fat: Vec<u32> = Vec::new();
    let mut body: Vec<u8> = Vec::new();
    let mut fat: Vec<u32> = Vec::new();
    // Appends data in whole sectors and returns the first one.
    let mut put = |data: &[u8], body: &mut Vec<u8>| -> u32 {
        if data.is_empty() {
            return ENDOFCHAIN;
        }
        let first = fat.len() as u32;
        let count = sectors(data.len(), SECTOR) as u32;
        fat.extend((1..count).map(|n| first + n));
        fat.push(ENDOFCHAIN);
        body.extend_from_slice(data);
        body.resize(body.len().next_multiple_of(SECTOR), 0);
        first
    };
    let mut places = Vec::new();
    for entry in entries {
        let data = entry.data.unwrap_or_default();
        places.push(if data.is_empty() {
            ENDOFCHAIN
        } else if data.len() < SMALL {
            let first = mini_fat.len() as u32;
            let count = sectors(data.len(), MINI) as u32;
            mini_fat.extend((1..count).map(|n| first + n));
            mini_fat.push(ENDOFCHAIN);
            mini_stream.extend_from_slice(data);
            mini_stream.resize(mini_stream.len().next_multiple_of(MINI), 0);
            first
        } else {
            put(data, &mut body)
        });
    }
    places[0] = put(&mini_stream, &mut body);
    let mut mini_table: Vec<u8> = mini_fat.iter().flat_map(|n| n.to_le_bytes()).collect();
    mini_table.resize(mini_table.len().next_multiple_of(SECTOR), 0xFF);
    let mini_first = put(&mini_table, &mut body);
    let mut directory = Vec::new();
    for (n, entry) in entries.iter().enumerate() {
        let name: Vec<u8> = entry
            .name
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut raw = [0_u8; 128];
        raw[..name.len()].copy_from_slice(&name);
        raw[64..66].copy_from_slice(&(name.len() as u16 + 2).to_le_bytes());
        raw[66] = match (n, entry.data) {
            (0, _) => 5,
            (_, None) => 1,
            (_, Some(_)) => 2,
        };
        raw[67] = 1;
        for (k, link) in entry.links.iter().enumerate() {
            let at = 68 + k * 4;
            raw[at..at + 4].copy_from_slice(&link.unwrap_or(FREESECT).to_le_bytes());
        }
        let size = if n == 0 {
            mini_stream.len()
        } else {
            entry.data.map_or(0, <[u8]>::len)
        };
        let first = if n > 0 && entry.data.is_none() {
            0
        } else {
            places[n]
        };
        raw[116..120].copy_from_slice(&first.to_le_bytes());
        raw[120..128].copy_from_slice(&(size as u64).to_le_bytes());
        directory.extend_from_slice(&raw);
    }
    // Free entries have no neighbours either.
    while !directory.len().is_multiple_of(SECTOR) {
        let mut raw = [0_u8; 128];
        raw[68..80].fill(0xFF);
        directory.extend_from_slice(&raw);
    }
    let directory_first = put(&directory, &mut body);
    // The tables of sectors describe themselves too.
    let used = fat.len();
    let per_sector = SECTOR / 4;
    let (mut tables, mut lists) = (1, 0);
    loop {
        let need = sectors(used + tables + lists, per_sector);
        let need_lists = need.saturating_sub(109).div_ceil(per_sector - 1);
        if (need, need_lists) == (tables, lists) {
            break;
        }
        (tables, lists) = (need, need_lists);
    }
    fat.extend(std::iter::repeat_n(FATSECT, tables));
    fat.extend(std::iter::repeat_n(DIFSECT, lists));
    fat.resize(tables * per_sector, FREESECT);
    body.extend(fat.iter().flat_map(|n| n.to_le_bytes()));
    let table_sectors: Vec<u32> = (used..used + tables).map(|n| n as u32).collect();
    let first_list = (used + tables) as u32;
    for (n, chunk) in table_sectors
        .get(109..)
        .unwrap_or_default()
        .chunks(per_sector - 1)
        .enumerate()
    {
        let mut list = chunk.to_vec();
        list.resize(per_sector - 1, FREESECT);
        list.push(if n + 1 < lists {
            first_list + n as u32 + 1
        } else {
            ENDOFCHAIN
        });
        body.extend(list.iter().flat_map(|n| n.to_le_bytes()));
    }
    let mut out = vec![0_u8; SECTOR];
    out[..8].copy_from_slice(&MAGIC);
    let mut number = |at: usize, value: u32| out[at..at + 4].copy_from_slice(&value.to_le_bytes());
    number(24, 0x0003_003E);
    number(28, 0x0009_FFFE);
    number(32, 6);
    number(44, tables as u32);
    number(48, directory_first);
    number(56, SMALL as u32);
    number(60, mini_first);
    number(64, sectors(mini_table.len(), SECTOR) as u32);
    number(68, if lists > 0 { first_list } else { ENDOFCHAIN });
    number(72, lists as u32);
    for n in 0..109 {
        number(
            76 + n * 4,
            table_sectors.get(n).copied().unwrap_or(FREESECT),
        );
    }
    out.extend_from_slice(&body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_of_any_size_come_back() {
        for size in [0, 1, 63, 64, 4095, 4096, 4097, 100_000, 9_000_000] {
            let data: Vec<u8> = (0..size).map(|n| (n * 7 % 251) as u8).collect();
            let entry = |name, data, links| Entry { name, data, links };
            let file = write_file(&[
                entry("Root Entry", None, [None, None, Some(1)]),
                entry("Folder", None, [None, Some(3), Some(2)]),
                entry("Small", Some(&b"abc"[..]), [None; 3]),
                entry("Stream", Some(&data), [None; 3]),
            ]);
            let streams = read_streams(&file).unwrap();
            assert_eq!(streams["Stream"], data, "{size}");
            assert_eq!(streams["Small"], b"abc", "{size}");
        }
        assert!(read_streams(b"PK").is_err());
    }
}
