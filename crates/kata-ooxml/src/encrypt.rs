//! Files protected with a password, in the format of Word (ECMA-376 agile encryption, and the
//! older standard encryption for reading).

use std::fmt::Write as _;

use aes::cipher::block_padding::NoPadding;
use aes::cipher::{BlockDecrypt, BlockDecryptMut, BlockEncryptMut, KeyInit, KeyIvInit};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

use kata_model::PasswordHash;

use crate::OoxmlError;
use crate::compound::{Entry, read_streams, write_file};
use crate::xml_tree::Node;

const SPINS: u32 = 100_000;
/// More would only keep the program busy.
const MOST_SPINS: u32 = 10_000_000;
const SEGMENT: usize = 4096;

const VERIFIER_INPUT: [u8; 8] = [0xFE, 0xA7, 0xD2, 0x76, 0x3B, 0x4B, 0x9E, 0x79];
const VERIFIER_VALUE: [u8; 8] = [0xD7, 0xAA, 0x0F, 0x6D, 0x30, 0x61, 0x34, 0x4E];
const KEY_VALUE: [u8; 8] = [0x14, 0x6E, 0x0B, 0xE7, 0xAB, 0xAC, 0xD0, 0xD6];
const MAC_KEY: [u8; 8] = [0x5F, 0xB2, 0xAD, 0x01, 0x0C, 0xB9, 0xE1, 0xF6];
const MAC_VALUE: [u8; 8] = [0xA0, 0x67, 0x7F, 0x02, 0xB2, 0x2C, 0x84, 0x33];

fn broken(what: &str) -> OoxmlError {
    OoxmlError::Compound(format!("the protected file is damaged ({what})"))
}

/// Whether a file is a document inside the container for protected ones.
pub fn is_encrypted_package(bytes: &[u8]) -> bool {
    read_streams(bytes).is_ok_and(|s| s.contains_key("EncryptedPackage"))
}

#[derive(Copy, Clone)]
enum HashKind {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl HashKind {
    fn named(name: &str) -> Option<Self> {
        match name.replace('-', "").to_ascii_uppercase().as_str() {
            "SHA1" => Some(Self::Sha1),
            "SHA256" => Some(Self::Sha256),
            "SHA384" => Some(Self::Sha384),
            "SHA512" => Some(Self::Sha512),
            _ => None,
        }
    }

    fn of(self, parts: &[&[u8]]) -> Vec<u8> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut hasher = D::new();
            for part in parts {
                hasher.update(part);
            }
            hasher.finalize().to_vec()
        }
        match self {
            Self::Sha1 => run::<Sha1>(parts),
            Self::Sha256 => run::<Sha256>(parts),
            Self::Sha384 => run::<Sha384>(parts),
            Self::Sha512 => run::<Sha512>(parts),
        }
    }

    fn mac(self, key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
        macro_rules! run {
            ($hash:ty) => {{
                let mut mac = <Hmac<$hash> as Mac>::new_from_slice(key).ok()?;
                mac.update(data);
                Some(mac.finalize().into_bytes().to_vec())
            }};
        }
        match self {
            Self::Sha1 => run!(Sha1),
            Self::Sha256 => run!(Sha256),
            Self::Sha384 => run!(Sha384),
            Self::Sha512 => run!(Sha512),
        }
    }
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn sized(mut bytes: Vec<u8>, len: usize) -> Vec<u8> {
    bytes.resize(len, 0x36);
    bytes
}

/// AES in CBC mode. The data has to be whole blocks.
fn cbc(key: &[u8], iv: &[u8], data: &mut [u8], encrypt: bool) -> Option<()> {
    macro_rules! run {
        ($aes:ty) => {
            if encrypt {
                let cipher = cbc::Encryptor::<$aes>::new_from_slices(key, iv).ok()?;
                let len = data.len();
                cipher.encrypt_padded_mut::<NoPadding>(data, len).ok()?;
            } else {
                let cipher = cbc::Decryptor::<$aes>::new_from_slices(key, iv).ok()?;
                cipher.decrypt_padded_mut::<NoPadding>(data).ok()?;
            }
        };
    }
    match key.len() {
        16 => run!(aes::Aes128),
        24 => run!(aes::Aes192),
        32 => run!(aes::Aes256),
        _ => return None,
    }
    Some(())
}

fn same(a: &[u8], b: &[u8]) -> bool {
    let differ = a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y));
    a.len() == b.len() && differ == 0
}

/// How a key is made and used.
struct Scheme {
    hash: HashKind,
    salt: Vec<u8>,
    block: usize,
    key_len: usize,
}

impl Scheme {
    fn read(node: &Node<'_>) -> Option<Self> {
        let number = |name| node.int(name).and_then(|n| usize::try_from(n).ok());
        let scheme = Self {
            hash: HashKind::named(node.attr("hashAlgorithm")?)?,
            salt: BASE64.decode(node.attr("saltValue")?).ok()?,
            block: number("blockSize")?,
            key_len: number("keyBits")? / 8,
        };
        let known = node.attr("cipherAlgorithm") == Some("AES")
            && node.attr("cipherChaining") == Some("ChainingModeCBC")
            && scheme.block == 16;
        known.then_some(scheme)
    }

    fn new() -> Result<Self, OoxmlError> {
        Ok(Self {
            hash: HashKind::Sha512,
            salt: random(16)?,
            block: 16,
            key_len: 32,
        })
    }

    fn iv(&self, block_key: &[u8]) -> Vec<u8> {
        sized(self.hash.of(&[&self.salt, block_key]), self.block)
    }

    /// What all keys that come from the password start with.
    fn stretch(&self, password: &str, spins: u32) -> Vec<u8> {
        let mut hash = self.hash.of(&[&self.salt, &utf16(password)]);
        for n in 0..spins {
            hash = self.hash.of(&[&n.to_le_bytes(), &hash]);
        }
        hash
    }

    fn key(&self, stretched: &[u8], block_key: &[u8]) -> Vec<u8> {
        sized(self.hash.of(&[stretched, block_key]), self.key_len)
    }

    /// Encrypts or decrypts the document itself, which has a new start for every segment.
    fn package(&self, key: &[u8], data: &mut [u8], encrypt: bool) -> Option<()> {
        for (n, segment) in data.chunks_mut(SEGMENT).enumerate() {
            let iv = self.iv(&(n as u32).to_le_bytes());
            cbc(key, &iv, segment, encrypt)?;
        }
        Some(())
    }
}

fn random(len: usize) -> Result<Vec<u8>, OoxmlError> {
    let mut out = vec![0; len];
    getrandom::fill(&mut out)
        .map_err(|e| OoxmlError::Compound(format!("there are no random numbers: {e}")))?;
    Ok(out)
}

/// Opens a protected document. `OoxmlError::InvalidPassword` if the password does not fit.
pub fn decrypt_ooxml_package(encrypted: &[u8], password: &str) -> Result<Vec<u8>, OoxmlError> {
    let mut streams = read_streams(encrypted)?;
    let info = streams.remove("EncryptionInfo");
    let info = info.ok_or_else(|| broken("no information about the encryption"))?;
    let package = streams.remove("EncryptedPackage");
    let package = package
        .filter(|p| p.len() >= 8)
        .ok_or_else(|| broken("no document"))?;
    let word = |at: usize| Some(u16::from_le_bytes(info.get(at..at + 2)?.try_into().ok()?));
    match (word(0), word(2)) {
        (Some(4), Some(4)) => open_agile(&info[8..], &package, password),
        (Some(2..=4), Some(2)) => open_standard(&info, &package, password),
        _ => Err(broken("an unknown kind of encryption")),
    }
}

/// The document without the filling at its end.
fn cut(mut data: Vec<u8>, package: &[u8]) -> Vec<u8> {
    let size = package[..8]
        .iter()
        .rev()
        .fold(0_u64, |n, b| n << 8 | u64::from(*b));
    data.truncate(usize::try_from(size).unwrap_or(usize::MAX));
    data
}

fn open_agile(info: &[u8], package: &[u8], password: &str) -> Result<Vec<u8>, OoxmlError> {
    let xml = std::str::from_utf8(info).map_err(|_| broken("information that is no text"))?;
    let xml = xml.trim_end_matches('\0');
    let root = Node::parse(xml, "encryption", &[]).ok_or_else(|| broken("empty information"))?;
    let unknown = || broken("an unknown kind of encryption");
    let data = root
        .child("keyData")
        .and_then(Scheme::read)
        .ok_or_else(unknown)?;
    let node = root.find("encryptedKey").ok_or_else(unknown)?;
    let own = Scheme::read(node).ok_or_else(unknown)?;
    let spins = node.int("spinCount").and_then(|n| u32::try_from(n).ok());
    let spins = spins.filter(|n| *n <= MOST_SPINS).ok_or_else(unknown)?;
    let value = |node: &Node<'_>, name: &str| -> Result<Vec<u8>, OoxmlError> {
        let text = node.attr(name).ok_or_else(|| broken(name))?;
        BASE64.decode(text).map_err(|_| broken(name))
    };
    let stretched = own.stretch(password, spins);
    let open = |name: &str, block_key: &[u8]| -> Result<Vec<u8>, OoxmlError> {
        let mut bytes = value(node, name)?;
        let key = own.key(&stretched, block_key);
        cbc(&key, &sized(own.salt.clone(), 16), &mut bytes, false).ok_or_else(|| broken(name))?;
        Ok(bytes)
    };
    let input = open("encryptedVerifierHashInput", &VERIFIER_INPUT)?;
    let expected = open("encryptedVerifierHashValue", &VERIFIER_VALUE)?;
    let actual = own.hash.of(&[&input]);
    if !same(&actual, expected.get(..actual.len()).unwrap_or_default()) {
        return Err(OoxmlError::InvalidPassword);
    }
    let mut key = open("encryptedKeyValue", &KEY_VALUE)?;
    key.truncate(data.key_len);
    if let Some(node) = root.child("dataIntegrity") {
        let open = |name: &str, block_key: &[u8]| -> Result<Vec<u8>, OoxmlError> {
            let mut bytes = value(node, name)?;
            cbc(&key, &data.iv(block_key), &mut bytes, false).ok_or_else(|| broken(name))?;
            Ok(bytes)
        };
        let len = data.hash.of(&[]).len();
        let mut mac_key = open("encryptedHmacKey", &MAC_KEY)?;
        mac_key.truncate(len);
        let expected = open("encryptedHmacValue", &MAC_VALUE)?;
        let actual = data.hash.mac(&mac_key, package).ok_or_else(unknown)?;
        if !same(&actual, expected.get(..len).unwrap_or_default()) {
            return Err(broken("it was changed after it was saved"));
        }
    }
    let mut out = package[8..].to_vec();
    out.truncate(out.len() / 16 * 16);
    data.package(&key, &mut out, false)
        .ok_or_else(|| broken("document"))?;
    Ok(cut(out, package))
}

/// The encryption of Word 2007.
fn open_standard(info: &[u8], package: &[u8], password: &str) -> Result<Vec<u8>, OoxmlError> {
    let long = |at: usize| Some(u32::from_le_bytes(info.get(at..at + 4)?.try_into().ok()?));
    let read = || {
        let header = usize::try_from(long(8)?).ok()?;
        let key_len = usize::try_from(long(12 + 16)?).ok()? / 8;
        let verifier = 12_usize.checked_add(header)?;
        let salt = info.get(verifier + 4..verifier + 20)?;
        let input = info.get(verifier + 20..verifier + 36)?;
        let value = info.get(verifier + 40..verifier + 72)?;
        Some((key_len, salt, input, value))
    };
    let (key_len, salt, input, value) = read().ok_or_else(|| broken("information"))?;
    let hash = HashKind::Sha1;
    let mut state = hash.of(&[salt, &utf16(password)]);
    for n in 0..50_000_u32 {
        state = hash.of(&[&n.to_le_bytes(), &state]);
    }
    state = hash.of(&[&state, &[0; 4]]);
    let half = |fill: u8| {
        let mut block = [fill; 64];
        block.iter_mut().zip(&state).for_each(|(b, s)| *b ^= s);
        hash.of(&[&block])
    };
    let mut key = half(0x36);
    key.extend(half(0x5C));
    key.truncate(key_len);
    let open = |bytes: &[u8]| -> Option<Vec<u8>> {
        let mut out = bytes.to_vec();
        out.truncate(out.len() / 16 * 16);
        macro_rules! run {
            ($aes:ty) => {{
                let cipher = <$aes>::new_from_slice(&key).ok()?;
                for block in out.chunks_exact_mut(16) {
                    cipher.decrypt_block(block.into());
                }
            }};
        }
        match key.len() {
            16 => run!(aes::Aes128),
            24 => run!(aes::Aes192),
            32 => run!(aes::Aes256),
            _ => return None,
        }
        Some(out)
    };
    let unknown = || broken("an unknown kind of encryption");
    let input = open(input).ok_or_else(unknown)?;
    let expected = open(value).ok_or_else(unknown)?;
    if !same(&hash.of(&[&input]), &expected[..20]) {
        return Err(OoxmlError::InvalidPassword);
    }
    Ok(cut(open(&package[8..]).ok_or_else(unknown)?, package))
}

/// Protects a document with a password, so that Word asks for it.
pub fn encrypt_ooxml_package(docx_bytes: &[u8], password: &str) -> Result<Vec<u8>, OoxmlError> {
    let failed = || broken("encrypting");
    let data = Scheme::new()?;
    let own = Scheme::new()?;
    let key = random(data.key_len)?;
    let mut package = (docx_bytes.len() as u64).to_le_bytes().to_vec();
    let mut body = docx_bytes.to_vec();
    body.resize(body.len().next_multiple_of(data.block), 0);
    data.package(&key, &mut body, true).ok_or_else(failed)?;
    package.extend(body);

    let stretched = own.stretch(password, SPINS);
    let close = |mut bytes: Vec<u8>, block_key: &[u8]| -> Result<String, OoxmlError> {
        let key = own.key(&stretched, block_key);
        cbc(&key, &own.salt, &mut bytes, true).ok_or_else(failed)?;
        Ok(BASE64.encode(bytes))
    };
    let input = random(16)?;
    let verifier = own.hash.of(&[&input]);
    let input = close(input, &VERIFIER_INPUT)?;
    let verifier = close(verifier, &VERIFIER_VALUE)?;
    let key_value = close(key.clone(), &KEY_VALUE)?;

    let mut mac_key = random(64)?;
    let mut mac = data.hash.mac(&mac_key, &package).ok_or_else(failed)?;
    cbc(&key, &data.iv(&MAC_KEY), &mut mac_key, true).ok_or_else(failed)?;
    cbc(&key, &data.iv(&MAC_VALUE), &mut mac, true).ok_or_else(failed)?;

    let how = |salt: &[u8]| {
        let mut out = String::from(r#"saltSize="16" blockSize="16" keyBits="256" hashSize="64" "#);
        out.push_str(r#"cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" "#);
        let _ = write!(
            out,
            r#"hashAlgorithm="SHA512" saltValue="{}""#,
            BASE64.encode(salt)
        );
        out
    };
    let (data_how, own_how) = (how(&data.salt), how(&own.salt));
    let (mac_key, mac) = (BASE64.encode(mac_key), BASE64.encode(mac));
    let space = "http://schemas.microsoft.com/office/2006";
    let mut info = vec![4, 0, 4, 0, 0x40, 0, 0, 0];
    info.extend_from_slice(
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n\
             <encryption xmlns=\"{space}/encryption\" xmlns:p=\"{space}/keyEncryptor/password\" \
             xmlns:c=\"{space}/keyEncryptor/certificate\"><keyData {data_how}/>\
             <dataIntegrity encryptedHmacKey=\"{mac_key}\" encryptedHmacValue=\"{mac}\"/>\
             <keyEncryptors><keyEncryptor uri=\"{space}/keyEncryptor/password\">\
             <p:encryptedKey spinCount=\"{SPINS}\" {own_how} \
             encryptedVerifierHashInput=\"{input}\" encryptedVerifierHashValue=\"{verifier}\" \
             encryptedKeyValue=\"{key_value}\"/></keyEncryptor></keyEncryptors></encryption>"
        )
        .as_bytes(),
    );
    Ok(container(&info, &package))
}

/// The streams around the document that say what was done to it.
fn container(info: &[u8], package: &[u8]) -> Vec<u8> {
    fn text(value: &str) -> Vec<u8> {
        let bytes = utf16(value);
        let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
        out.extend(bytes);
        out.resize(out.len().next_multiple_of(4), 0);
        out
    }
    fn numbers(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|n| n.to_le_bytes()).collect()
    }
    let versions = numbers(&[1, 1, 1]);
    let version = [text("Microsoft.Container.DataSpaces"), versions.clone()].concat();
    let space = "StrongEncryptionDataSpace";
    let transform = "StrongEncryptionTransform";
    let entry = [numbers(&[1, 0]), text("EncryptedPackage"), text(space)].concat();
    let map = [numbers(&[8, 1, entry.len() as u32 + 4]), entry].concat();
    let spaces = [numbers(&[8, 1]), text(transform)].concat();
    let id = text("{FF9A3F03-56EF-4613-BDD5-5A41C1D07246}");
    let primary = [
        numbers(&[id.len() as u32 + 8, 1]),
        id,
        text("Microsoft.Container.EncryptionTransform"),
        versions,
        numbers(&[0, 0, 0, 4]),
    ]
    .concat();
    let folder = |name, links| Entry {
        name,
        data: None,
        links,
    };
    let file = |name, data, links| Entry {
        name,
        data: Some(data),
        links,
    };
    // Entries of a folder are in a tree by the length of their names, then by the names.
    write_file(&[
        folder("Root Entry", [None, None, Some(1)]),
        file("EncryptionInfo", info, [Some(2), Some(3), None]),
        folder("\u{6}DataSpaces", [None, None, Some(4)]),
        file("EncryptedPackage", package, [None; 3]),
        folder("DataSpaceInfo", [Some(5), Some(6), Some(7)]),
        file("DataSpaceMap", &map, [Some(8), None, None]),
        folder("TransformInfo", [None, None, Some(9)]),
        file(space, &spaces, [None; 3]),
        file("Version", &version, [None; 3]),
        folder(transform, [None, None, Some(10)]),
        file("\u{6}Primary", &primary, [None; 3]),
    ])
}

/// How a password that unlocks editing is stored.
pub fn hash_editing_password(password: &str) -> Result<PasswordHash, OoxmlError> {
    let salt = random(16)?;
    let hash = editing_hash(HashKind::Sha512, &old_hash(password), &salt, SPINS);
    Ok(PasswordHash {
        algorithm: "SHA-512".into(),
        hash: BASE64.encode(hash),
        salt: BASE64.encode(salt),
        spins: SPINS,
    })
}

pub fn is_editing_password(known: &PasswordHash, password: &str) -> bool {
    let salt = BASE64.decode(&known.salt).unwrap_or_default();
    let (Some(kind), Ok(expected)) = (
        HashKind::named(&known.algorithm),
        BASE64.decode(&known.hash),
    ) else {
        return false;
    };
    // Some programs leave out the first step.
    [old_hash(password), password.to_string()]
        .iter()
        .any(|text| same(&editing_hash(kind, text, &salt, known.spins), &expected))
}

/// Word hashes a hash that is as old as Word 95.
fn editing_hash(hash: HashKind, text: &str, salt: &[u8], spins: u32) -> Vec<u8> {
    let mut state = hash.of(&[salt, &utf16(text)]);
    for n in 0..spins.min(MOST_SPINS) {
        state = hash.of(&[&state, &n.to_le_bytes()]);
    }
    state
}

fn old_hash(password: &str) -> String {
    const START: [u16; 15] = [
        0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F,
        0x84F9, 0x280C, 0xA96A, 0x4EC3,
    ];
    const MATRIX: [[u16; 7]; 15] = [
        [0xAEFC, 0x4DD9, 0x9BB2, 0x2745, 0x4E8A, 0x9D14, 0x2A09],
        [0x7B61, 0xF6C2, 0xFDA5, 0xEB6B, 0xC6F7, 0x9DCF, 0x2BBF],
        [0x4563, 0x8AC6, 0x05AD, 0x0B5A, 0x16B4, 0x2D68, 0x5AD0],
        [0x0375, 0x06EA, 0x0DD4, 0x1BA8, 0x3750, 0x6EA0, 0xDD40],
        [0xD849, 0xA0B3, 0x5147, 0xA28E, 0x553D, 0xAA7A, 0x44D5],
        [0x6F45, 0xDE8A, 0xAD35, 0x4A4B, 0x9496, 0x390D, 0x721A],
        [0xEB23, 0xC667, 0x9CEF, 0x29FF, 0x53FE, 0xA7FC, 0x5FD9],
        [0x47D3, 0x8FA6, 0x0F6D, 0x1EDA, 0x3DB4, 0x7B68, 0xF6D0],
        [0xB861, 0x60E3, 0xC1C6, 0x93AD, 0x377B, 0x6EF6, 0xDDEC],
        [0x45A0, 0x8B40, 0x06A1, 0x0D42, 0x1A84, 0x3508, 0x6A10],
        [0xAA51, 0x4483, 0x8906, 0x022D, 0x045A, 0x08B4, 0x1168],
        [0x76B4, 0xED68, 0xCAF1, 0x85C3, 0x1BA7, 0x374E, 0x6E9C],
        [0x3730, 0x6E60, 0xDCC0, 0xA9A1, 0x4363, 0x86C6, 0x1DAD],
        [0x3331, 0x6662, 0xCCC4, 0x89A9, 0x0373, 0x06E6, 0x0DCC],
        [0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4],
    ];
    let letters = password
        .encode_utf16()
        .take(15)
        .map(|c| match c.to_le_bytes() {
            [0, high] => high,
            [low, _] => low,
        });
    let letters: Vec<u8> = letters.collect();
    let Some(mut high) = letters.len().checked_sub(1).map(|n| START[n]) else {
        return "00000000".into();
    };
    for (letter, row) in letters.iter().zip(&MATRIX[15 - letters.len()..]) {
        for (bit, value) in row.iter().enumerate() {
            if letter & (1 << bit) != 0 {
                high ^= value;
            }
        }
    }
    let turn = |v: u16| (v >> 14) & 1 | (v << 1) & 0x7FFF;
    let low = letters.iter().rev().fold(0, |v, c| turn(v) ^ u16::from(*c));
    let low = turn(low) ^ letters.len() as u16 ^ 0xCE4B;
    let value = u32::from(high) << 16 | u32::from(low);
    value
        .to_le_bytes()
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02X}");
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_hash_is_that_of_the_standard() {
        // The example in ECMA-376, part 4, for `w:documentProtection`
        assert_eq!(old_hash("Example"), "7EEDCE64");
    }

    #[test]
    fn passwords_for_editing_are_checked() {
        let known = hash_editing_password("Example").unwrap();
        assert!(is_editing_password(&known, "Example"));
        assert!(!is_editing_password(&known, "example"));
        assert!(!is_editing_password(&known, ""));
    }

    #[test]
    fn protected_documents_open_with_their_password_only() {
        for len in [0, 1, 15, 16, 4095, 4096, 4097, 70_000] {
            let doc: Vec<u8> = (0..len).map(|n| (n % 253) as u8).collect();
            let file = encrypt_ooxml_package(&doc, "p\u{e4}ss \u{1F511}").unwrap();
            assert!(is_encrypted_package(&file));
            assert_eq!(
                decrypt_ooxml_package(&file, "p\u{e4}ss \u{1F511}").unwrap(),
                doc
            );
        }
        let file = encrypt_ooxml_package(b"text", "right").unwrap();
        let wrong = decrypt_ooxml_package(&file, "wrong");
        assert!(matches!(wrong, Err(OoxmlError::InvalidPassword)));
    }
}
