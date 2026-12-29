use std::collections::BTreeMap;

use kata_model::{
    DocOp, Document, Paragraph, ParagraphProps, Run, RunProps, Selection, Transaction,
};

use crate::IoError;

const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const FATSECT: u32 = 0xFFFF_FFFD;
const DIFSECT: u32 = 0xFFFF_FFFC;

/// Imports a legacy Microsoft Word 97–2003 binary `.doc` file (OLE2 Compound File Binary Format +
/// `WordDocument` FIB + `0Table`/`1Table` CLX Piece Table) into a Kata `Document`.
pub fn import_legacy_doc_bytes(bytes: &[u8]) -> Result<Document, IoError> {
    if bytes.len() < 512 || bytes[..8] != OLE2_MAGIC {
        return Err(IoError::Format(
            "not a valid Word 97-2003 OLE2 (.doc) binary file".into(),
        ));
    }

    let streams = parse_ole2_streams(bytes)?;
    let word_doc = streams.get("WordDocument").ok_or_else(|| {
        IoError::Format("OLE2 container is missing the WordDocument stream".into())
    })?;

    let raw_text = extract_word_doc_text(word_doc, &streams)?;
    Ok(text_to_document(&raw_text))
}

fn parse_ole2_streams(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, IoError> {
    let sector_shift = read_u16(bytes, 30).unwrap_or(9);
    if !(9..=12).contains(&sector_shift) {
        return Err(IoError::Format(format!(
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
    while cur_difat < DIFSECT && difat_steps < difat_count.min(1024) {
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
    let mut entries: Vec<(String, u8, u32, usize)> = Vec::new();

    for entry in dir_bytes.as_chunks::<128>().0 {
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
            entries.push((name, obj_type, start_sect, size));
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
    let max_hops = fat.len().clamp(1, 65536);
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
    let max_hops = mini_fat.len().clamp(1, 65536);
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

/// Extracts text from `WordDocument` using the MS-DOC FIB + `0Table`/`1Table` CLX Piece Table.
fn extract_word_doc_text(
    word_doc: &[u8],
    streams: &BTreeMap<String, Vec<u8>>,
) -> Result<String, IoError> {
    if word_doc.len() < 64 {
        return Err(IoError::Format("WordDocument stream too short".into()));
    }
    let flags = read_u16(word_doc, 0x0A).unwrap_or(0);
    let encrypted = (flags & 0x0100) != 0;
    if encrypted {
        return Err(IoError::Format(
            "password-encrypted Word 97-2003 (.doc) files are not supported".into(),
        ));
    }
    let table_name = if (flags & 0x0200) != 0 {
        "1Table"
    } else {
        "0Table"
    };

    // Primary path: MS-DOC Word 97-2003 Piece Table (`fcClx` at 0x01A2, `lcbClx` at 0x01A6)
    if word_doc.len() >= 0x01AA
        && let Some(table_stream) = streams.get(table_name)
    {
        let fc_clx = read_u32(word_doc, 0x01A2).unwrap_or(0) as usize;
        let lcb_clx = read_u32(word_doc, 0x01A6).unwrap_or(0) as usize;
        if lcb_clx > 0
            && let Some(clx) = table_stream.get(fc_clx..fc_clx.saturating_add(lcb_clx))
            && let Some(extracted) = parse_clx_piece_table(word_doc, clx)
        {
            return Ok(extracted);
        }
    }

    // Fallback path: direct `fcMin..fcMac` or `ccpText` extraction for minimal/older Word 6.0/95 files
    let fc_min = read_u32(word_doc, 0x18).unwrap_or(0) as usize;
    let fc_mac = read_u32(word_doc, 0x1C).unwrap_or(0) as usize;
    if fc_mac > fc_min && fc_mac <= word_doc.len() {
        return Ok(decode_cp1252(&word_doc[fc_min..fc_mac]));
    }

    // Last-resort printable CP1252 scan
    Ok(decode_cp1252(word_doc)
        .chars()
        .filter(|&c| c == '\r' || c == '\n' || c == '\t' || !c.is_control())
        .collect())
}

fn parse_clx_piece_table(word_doc: &[u8], clx: &[u8]) -> Option<String> {
    let mut pos = 0_usize;
    while pos < clx.len() {
        match clx[pos] {
            0x01 => {
                // Prc (Grpprl): 1 byte type + 2 bytes cbGrpprl + data
                let cb = read_u16(clx, pos + 1)? as usize;
                pos = pos.checked_add(3 + cb)?;
            }
            0x02 => {
                // Pcdt: 1 byte type + 4 bytes lcb + PlcPcd
                let lcb = read_u32(clx, pos + 1)? as usize;
                let plc = clx.get(pos + 5..pos + 5 + lcb)?;
                if plc.len() < 16 || (plc.len() - 4) % 12 != 0 {
                    return None;
                }
                let n_pieces = (plc.len() - 4) / 12;
                let pcd_base = (n_pieces + 1) * 4;
                let mut out = String::new();
                for i in 0..n_pieces {
                    let cp_start = read_u32(plc, i * 4)? as usize;
                    let cp_end = read_u32(plc, (i + 1) * 4)? as usize;
                    if cp_end <= cp_start {
                        continue;
                    }
                    let char_count = cp_end - cp_start;
                    let pcd = plc.get(pcd_base + i * 8..pcd_base + (i + 1) * 8)?;
                    let fc_raw = read_u32(pcd, 2)?;
                    let is_compressed = (fc_raw & 0x4000_0000) != 0;
                    if is_compressed {
                        let byte_off = ((fc_raw & !0x4000_0000) / 2) as usize;
                        if let Some(slice) =
                            word_doc.get(byte_off..byte_off.saturating_add(char_count))
                        {
                            out.push_str(&decode_cp1252(slice));
                        }
                    } else {
                        let byte_off = fc_raw as usize;
                        if let Some(slice) =
                            word_doc.get(byte_off..byte_off.saturating_add(char_count * 2))
                        {
                            let u16s: Vec<u16> = slice
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|c| u16::from_le_bytes(*c))
                                .collect();
                            out.push_str(&String::from_utf16_lossy(&u16s));
                        }
                    }
                }
                return Some(out);
            }
            _ => break,
        }
    }
    None
}

fn text_to_document(raw: &str) -> Document {
    // Strip MS-DOC field instructions (`\x13 ... \x14 visible \x15`) while keeping visible text
    let mut cleaned = String::with_capacity(raw.len());
    let mut in_field_code = false;
    for ch in raw.chars() {
        match ch {
            '\x13' => in_field_code = true,
            '\x14' | '\x15' => in_field_code = false,
            '\x07' if !in_field_code => cleaned.push('\t'),
            '\x0B' | '\r' | '\x0C' if !in_field_code => cleaned.push('\n'),
            c if !in_field_code && (c == '\t' || !c.is_control()) => cleaned.push(c),
            _ => {}
        }
    }

    let mut doc = Document::new_empty();
    let first_pid = doc.first_paragraph_id();
    let mut lines: Vec<&str> = cleaned.split('\n').collect();
    while lines.len() > 1 && lines.last().is_some_and(|s| s.is_empty()) {
        lines.pop();
    }

    let mut ops = Vec::new();
    if let Some(first) = lines.first()
        && !first.is_empty()
    {
        ops.push(DocOp::ReplaceRuns {
            para: first_pid,
            runs: vec![Run::text((*first).to_string(), RunProps::default())],
        });
    }
    for (block_idx, line) in (1_usize..).zip(lines.iter().skip(1)) {
        let pid = doc.alloc_node_id();
        let para = if line.is_empty() {
            Paragraph::new(pid, ParagraphProps::default())
        } else {
            Paragraph::with_text(pid, *line, ParagraphProps::default())
        };
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx,
            paragraph: para,
        });
    }
    if !ops.is_empty() {
        let _ = doc.apply(Transaction::new("Import Word 97-2003 (.doc)", ops));
    }
    doc.selection = Selection::caret(kata_model::DocPos::body(first_pid, 0));
    doc
}

/// Decodes Windows-1252 (CP1252) bytes used in compressed MS-DOC pieces into UTF-8.
fn decode_cp1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{0081}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{008D}', 'Ž',
        '\u{008F}', '\u{0090}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{009D}', 'ž', 'Ÿ',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x80..=0x9F).contains(&b) {
            out.push(HIGH[(b - 0x80) as usize]);
        } else {
            out.push(char::from(b));
        }
    }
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

/// Builds a spec-compliant OLE2 v3 Word 97–2003 (`.doc`) binary fixture containing UTF-16LE text
/// and a valid `1Table` CLX Piece Table (used by integration tests to verify `.doc` import).
pub fn build_minimal_legacy_doc_bytes(paragraphs: &[&str]) -> Vec<u8> {
    let joined = format!("{}\r", paragraphs.join("\r"));
    let utf16_units: Vec<u16> = joined.encode_utf16().collect();
    let text_offset = 0x0200_usize;

    // 1. Build WordDocument stream (padded >= 4096 bytes so it uses regular FAT sectors)
    let mut word_doc = vec![0_u8; (text_offset + utf16_units.len() * 2).max(4096)];
    // FIB header
    word_doc[0x00..0x02].copy_from_slice(&0xA5EC_u16.to_le_bytes()); // wIdent
    word_doc[0x02..0x04].copy_from_slice(&0x00C1_u16.to_le_bytes()); // nFib (Word 97)
    word_doc[0x0A..0x0C].copy_from_slice(&0x0200_u16.to_le_bytes()); // flags: fWhichTblStm = 1Table
    // Text bytes at 0x0200 (UTF-16LE)
    for (i, &u) in utf16_units.iter().enumerate() {
        word_doc[text_offset + i * 2..text_offset + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }

    // 2. Build 1Table stream with CLX Piece Table (1 piece covering all UTF-16LE chars)
    // PlcPcd: CP[0]=0, CP[1]=len, PCD[0]=(0, fc=text_offset, prm=0) => 4 + 4 + 8 = 16 bytes
    let mut clx = Vec::new();
    clx.push(0x02); // Pcdt
    clx.extend_from_slice(&16_u32.to_le_bytes()); // lcb
    clx.extend_from_slice(&0_u32.to_le_bytes()); // CP[0]
    clx.extend_from_slice(&(utf16_units.len() as u32).to_le_bytes()); // CP[1]
    clx.extend_from_slice(&0_u16.to_le_bytes()); // PCD.abc
    clx.extend_from_slice(&(text_offset as u32).to_le_bytes()); // PCD.fc (UTF-16LE, bit 30 clear)
    clx.extend_from_slice(&0_u16.to_le_bytes()); // PCD.prm

    word_doc[0x01A2..0x01A6].copy_from_slice(&0_u32.to_le_bytes()); // fcClx = 0
    word_doc[0x01A6..0x01AA].copy_from_slice(&(clx.len() as u32).to_le_bytes()); // lcbClx

    let mut table_stream = clx;
    if table_stream.len() < 4096 {
        table_stream.resize(4096, 0);
    }

    // 3. Pack OLE2 v3 container (512-byte sectors):
    // Sector 0: FAT
    // Sector 1: Directory (Root Entry, WordDocument, 1Table)
    // Sectors 2..2+w_sects: WordDocument
    // Sectors 2+w_sects..: 1Table
    let sector_size = 512_usize;
    let w_sects = word_doc.len().div_ceil(sector_size);
    let t_sects = table_stream.len().div_ceil(sector_size);
    let w_start = 2_u32;
    let t_start = w_start + (w_sects as u32);
    let total_sects = 2 + w_sects + t_sects;

    let mut out = vec![0_u8; 512 + total_sects * sector_size];
    // OLE2 Header (512 bytes)
    out[0..8].copy_from_slice(&OLE2_MAGIC);
    out[24..26].copy_from_slice(&0x003E_u16.to_le_bytes()); // Minor version
    out[26..28].copy_from_slice(&0x0003_u16.to_le_bytes()); // Major version 3
    out[28..30].copy_from_slice(&0xFFFE_u16.to_le_bytes()); // Byte order little-endian
    out[30..32].copy_from_slice(&9_u16.to_le_bytes()); // Sector shift 512
    out[32..34].copy_from_slice(&6_u16.to_le_bytes()); // Mini sector shift 64
    out[44..48].copy_from_slice(&1_u32.to_le_bytes()); // Number of FAT sectors
    out[48..52].copy_from_slice(&1_u32.to_le_bytes()); // First Directory sector = 1
    out[56..60].copy_from_slice(&4096_u32.to_le_bytes()); // Mini stream cutoff
    out[60..64].copy_from_slice(&ENDOFCHAIN.to_le_bytes()); // First MiniFAT sector
    out[68..72].copy_from_slice(&ENDOFCHAIN.to_le_bytes()); // First DIFAT sector
    for i in 0..109 {
        let val = if i == 0 { 0_u32 } else { FREESECT };
        out[76 + i * 4..80 + i * 4].copy_from_slice(&val.to_le_bytes());
    }

    // Sector 0: FAT
    let fat_base = 512;
    for i in 0..128 {
        out[fat_base + i * 4..fat_base + (i + 1) * 4].copy_from_slice(&FREESECT.to_le_bytes());
    }
    let write_fat = |buf: &mut [u8], idx: u32, next: u32| {
        let o = fat_base + (idx as usize) * 4;
        buf[o..o + 4].copy_from_slice(&next.to_le_bytes());
    };
    write_fat(&mut out, 0, FATSECT);
    write_fat(&mut out, 1, ENDOFCHAIN);
    for i in 0..w_sects {
        let s = w_start + (i as u32);
        let next = if i + 1 < w_sects { s + 1 } else { ENDOFCHAIN };
        write_fat(&mut out, s, next);
    }
    for i in 0..t_sects {
        let s = t_start + (i as u32);
        let next = if i + 1 < t_sects { s + 1 } else { ENDOFCHAIN };
        write_fat(&mut out, s, next);
    }

    // Sector 1: Directory entries (Root Entry, WordDocument, 1Table)
    let dir_base = 512 + sector_size;
    write_dir_entry(
        &mut out[dir_base..dir_base + 128],
        "Root Entry",
        5,
        ENDOFCHAIN,
        0,
    );
    write_dir_entry(
        &mut out[dir_base + 128..dir_base + 256],
        "WordDocument",
        2,
        w_start,
        word_doc.len() as u32,
    );
    write_dir_entry(
        &mut out[dir_base + 256..dir_base + 384],
        "1Table",
        2,
        t_start,
        table_stream.len() as u32,
    );

    // Copy stream payloads
    let w_off = 512 + (w_start as usize) * sector_size;
    out[w_off..w_off + word_doc.len()].copy_from_slice(&word_doc);
    let t_off = 512 + (t_start as usize) * sector_size;
    out[t_off..t_off + table_stream.len()].copy_from_slice(&table_stream);

    out
}

fn write_dir_entry(slot: &mut [u8], name: &str, obj_type: u8, start_sect: u32, size: u32) {
    let mut u16s: Vec<u16> = name.encode_utf16().collect();
    u16s.push(0);
    for (i, &u) in u16s.iter().enumerate() {
        slot[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }
    slot[64..66].copy_from_slice(&((u16s.len() * 2) as u16).to_le_bytes());
    slot[66] = obj_type;
    slot[67] = 1; // black node
    slot[68..72].copy_from_slice(&FREESECT.to_le_bytes());
    slot[72..76].copy_from_slice(&FREESECT.to_le_bytes());
    slot[76..80].copy_from_slice(&FREESECT.to_le_bytes());
    slot[116..120].copy_from_slice(&start_sect.to_le_bytes());
    slot[120..124].copy_from_slice(&size.to_le_bytes());
}
