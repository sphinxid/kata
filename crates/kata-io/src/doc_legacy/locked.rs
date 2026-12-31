//! Opens `.doc` files that are protected with a password (RC4, with 40 bits or as Windows has it).

use std::collections::BTreeMap;

use md5::{Digest, Md5};
use sha1::Sha1;

use super::bytes::{u16_at, u32_at};
use super::stream;
use crate::IoError;

/// The key changes after each block.
const BLOCK: usize = 512;
/// The start of the main stream is not locked.
const OPEN: usize = 68;

struct Rc4 {
    state: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    fn new(key: &[u8]) -> Self {
        let mut state: [u8; 256] = std::array::from_fn(|n| n as u8);
        let mut j = 0_u8;
        for i in 0..256 {
            j = j.wrapping_add(state[i]).wrapping_add(key[i % key.len()]);
            state.swap(i, usize::from(j));
        }
        Self { state, i: 0, j: 0 }
    }

    fn apply(&mut self, bytes: &mut [u8]) {
        for byte in bytes {
            self.i = self.i.wrapping_add(1);
            let a = self.state[usize::from(self.i)];
            self.j = self.j.wrapping_add(a);
            let b = self.state[usize::from(self.j)];
            self.state.swap(usize::from(self.i), usize::from(self.j));
            *byte ^= self.state[usize::from(a.wrapping_add(b))];
        }
    }
}

/// What the keys of all blocks are made from.
enum Secret {
    Short([u8; 5]),
    Windows { hash: Vec<u8>, bits: usize },
}

impl Secret {
    fn key(&self, block: u32) -> Vec<u8> {
        match self {
            Self::Short(hash) => {
                let mut md5 = Md5::new();
                md5.update(hash);
                md5.update(block.to_le_bytes());
                md5.finalize().to_vec()
            }
            Self::Windows { hash, bits } => {
                let mut sha = Sha1::new();
                sha.update(hash);
                sha.update(block.to_le_bytes());
                let mut key = sha.finalize()[..(bits / 8).clamp(5, 16)].to_vec();
                if *bits <= 40 {
                    key.resize(16, 0);
                }
                key
            }
        }
    }

    fn open(&self, bytes: &mut [u8]) {
        for (n, block) in bytes.chunks_mut(BLOCK).enumerate() {
            Rc4::new(&self.key(n as u32)).apply(block);
        }
    }
}

fn letters(password: &str) -> Vec<u8> {
    password.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// The secret, if the password is right. `None` if the kind of lock is unknown.
fn secret(head: &[u8], password: &str) -> Option<Result<Secret, IoError>> {
    let part = |from: usize, len: usize| head.get(from..from.checked_add(len)?);
    match (u16_at(head, 0)?, u16_at(head, 2)?) {
        (1, 1) => {
            let first = Md5::digest(letters(password));
            let mut md5 = Md5::new();
            for _ in 0..16 {
                md5.update(&first[..5]);
                md5.update(part(4, 16)?);
            }
            let secret = Secret::Short(md5.finalize()[..5].try_into().ok()?);
            let mut check = part(20, 32)?.to_vec();
            Rc4::new(&secret.key(0)).apply(&mut check);
            let right = Md5::digest(&check[..16])[..] == check[16..];
            Some(if right {
                Ok(secret)
            } else {
                Err(IoError::PasswordNeeded)
            })
        }
        (2..=4, 2) => {
            let about = u32_at(head, 8)? as usize;
            let bits = u32_at(head, 12 + 16)? as usize;
            let own = 12 + about;
            let mut sha = Sha1::new();
            sha.update(part(own + 4, 16)?);
            sha.update(letters(password));
            let secret = Secret::Windows {
                hash: sha.finalize().to_vec(),
                bits: if bits == 0 { 40 } else { bits },
            };
            let mut check = part(own + 20, 16)?.to_vec();
            check.extend_from_slice(part(own + 40, 20)?);
            Rc4::new(&secret.key(0)).apply(&mut check);
            let right = Sha1::digest(&check[..16])[..] == check[16..];
            Some(if right {
                Ok(secret)
            } else {
                Err(IoError::PasswordNeeded)
            })
        }
        _ => None,
    }
}

/// The streams as they were before they were protected.
pub(super) fn unlocked(
    streams: &BTreeMap<String, Vec<u8>>,
    password: Option<&str>,
) -> Result<BTreeMap<String, Vec<u8>>, IoError> {
    let other =
        || IoError::Format("this .doc file is protected in a way Kata does not know".into());
    let main = stream(streams, "WordDocument").ok_or_else(other)?;
    let flags = u16_at(main, 0x0A).unwrap_or(0);
    let name = if flags & 0x0200 == 0 {
        "0Table"
    } else {
        "1Table"
    };
    let table = stream(streams, name).ok_or_else(other)?;
    // An older way of hiding text, and files from before Word 97
    if flags & 0x8000 != 0 || u16_at(main, 2).is_none_or(|v| v < 0x00C1) {
        return Err(other());
    }
    let size = u32_at(main, 0x0E).unwrap_or(0) as usize;
    let head = table.get(..size).ok_or_else(other)?;
    // Whether this can be opened at all is told before the password is asked for.
    let found = secret(head, password.unwrap_or_default()).ok_or_else(other)?;
    let secret = found?;
    let mut out = streams.clone();
    for (stream, bytes) in &mut out {
        let open = if stream.eq_ignore_ascii_case("WordDocument") {
            OPEN
        } else if stream.eq_ignore_ascii_case(name) {
            size
        } else if stream.eq_ignore_ascii_case("Data") {
            0
        } else {
            continue;
        };
        let start = bytes.get(..open).map(<[u8]>::to_vec).unwrap_or_default();
        secret.open(bytes);
        bytes[..start.len()].copy_from_slice(&start);
        if open == OPEN {
            // It is not locked any more.
            bytes[0x0B] &= !1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc4_gives_the_known_bytes() {
        let mut text = *b"Plaintext";
        Rc4::new(b"Key").apply(&mut text);
        assert_eq!(text, [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
    }
}
