//! Certificates and the keys that belong to them, from files or made here.

use aes::cipher::block_padding::Pkcs7;
use aes::cipher::{BlockDecryptMut, KeyIvInit};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, Mac};
use ring::rand::SystemRandom;
use ring::signature::{
    self as algorithms, EcdsaKeyPair, KeyPair, RsaKeyPair, UnparsedPublicKey, VerificationAlgorithm,
};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

use super::der::{self, Item, OCTETS, SEQUENCE, SET, integer, oid, wrap};

const RSA: &str = "1.2.840.113549.1.1.1";
const ELLIPTIC: &str = "1.2.840.10045.2.1";
const P256: &str = "1.2.840.10045.3.1.7";
const P384: &str = "1.3.132.0.34";
/// Attempts are slow on purpose, but a damaged file must not keep the program busy.
const MOST_ROUNDS: u32 = 10_000_000;

/// What a certificate says about its owner.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Certificate {
    pub(super) der: Vec<u8>,
    /// Who it belongs to
    pub subject: String,
    /// Who vouches for that
    pub issuer: String,
    /// The first and last moment it is meant for, as `YYYYMMDDHHMMSS`
    pub valid: (String, String),
    /// All of the issuer, as it stands in signatures
    pub(super) issuer_name: String,
    pub(super) serial: String,
    pub(super) key: Key,
    pub(super) own_name: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Key {
    #[default]
    Unknown,
    Rsa(Vec<u8>),
    P256(Vec<u8>),
    P384(Vec<u8>),
}

/// How a signature is made
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    pub fn of(self, bytes: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha1 => Sha1::digest(bytes).to_vec(),
            Self::Sha256 => Sha256::digest(bytes).to_vec(),
            Self::Sha384 => Sha384::digest(bytes).to_vec(),
            Self::Sha512 => Sha512::digest(bytes).to_vec(),
        }
    }
}

const NAMES: [(&str, &str); 10] = [
    ("2.5.4.3", "CN"),
    ("2.5.4.6", "C"),
    ("2.5.4.7", "L"),
    ("2.5.4.8", "S"),
    ("2.5.4.9", "STREET"),
    ("2.5.4.10", "O"),
    ("2.5.4.11", "OU"),
    ("0.9.2342.19200300.100.1.25", "DC"),
    ("0.9.2342.19200300.100.1.1", "UID"),
    ("1.2.840.113549.1.9.1", "E"),
];

/// The parts of a name: what they are and their text.
fn name_parts(name: Item<'_>) -> Vec<(String, String)> {
    let parts = name.items().into_iter().flat_map(Item::items);
    parts
        .filter_map(|pair| {
            let [kind, value] = pair.items()[..] else {
                return None;
            };
            Some((kind.oid()?, value.text()))
        })
        .collect()
}

/// A name for people: the common name, or whatever there is.
fn plain_name(parts: &[(String, String)]) -> String {
    let find = |id: &str| parts.iter().find(|p| p.0 == id);
    let best = ["2.5.4.3", "2.5.4.11", "2.5.4.10", "1.2.840.113549.1.9.1"];
    let found = best.into_iter().find_map(find).or(parts.first());
    found.map_or_else(|| "Unknown".into(), |p| p.1.clone())
}

/// A name as signatures write it, from the last part to the first.
fn whole_name(parts: &[(String, String)]) -> String {
    let show = |(id, value): &(String, String)| {
        let kind = NAMES.iter().find(|n| n.0 == id);
        let kind = kind.map_or_else(|| format!("OID.{id}"), |n| n.1.to_string());
        let special = |c: char| ",+\"\\<>;=".contains(c);
        let edges = value.starts_with([' ', '#']) || value.ends_with(' ');
        if value.contains(special) || edges {
            format!("{kind}=\"{}\"", value.replace('"', "\"\""))
        } else {
            format!("{kind}={value}")
        }
    };
    let all: Vec<String> = parts.iter().rev().map(show).collect();
    all.join(", ")
}

fn moment(item: Item<'_>) -> Option<String> {
    let text = std::str::from_utf8(item.content)
        .ok()?
        .trim_end_matches('Z');
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match (item.tag, text.len()) {
        (0x17, 12) => {
            let century = if text < "50" { "20" } else { "19" };
            Some(format!("{century}{text}"))
        }
        (0x18, 14) => Some(text.into()),
        _ => None,
    }
}

impl Certificate {
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        let whole = der::first(bytes)?.of(SEQUENCE)?;
        let body = whole.items().into_iter().next()?.of(SEQUENCE)?;
        let mut parts = body.items().into_iter().peekable();
        parts.next_if(|p| p.tag == 0xA0);
        let serial = parts.next()?.of(der::INTEGER)?;
        parts.next()?;
        let (issuer, valid, subject) = (parts.next()?, parts.next()?, parts.next()?);
        let key = parts.next()?;
        let [from, to] = valid.items()[..] else {
            return None;
        };
        let (issued, owned) = (name_parts(issuer), name_parts(subject));
        Some(Self {
            der: whole.whole.to_vec(),
            subject: plain_name(&owned),
            issuer: plain_name(&issued),
            valid: (moment(from)?, moment(to)?),
            issuer_name: whole_name(&issued),
            serial: der::decimal(serial.content),
            key: read_key(key).unwrap_or_default(),
            own_name: issuer.whole == subject.whole,
        })
    }

    /// Whether nobody but its owner vouches for it.
    pub fn is_self_made(&self) -> bool {
        self.own_name
    }

    /// Whether it is meant for a moment, given as `2026-12-31T10:00:00Z`.
    pub fn covers(&self, time: &str) -> bool {
        let digits: String = time.chars().filter(char::is_ascii_digit).collect();
        let time = digits.get(..14).unwrap_or(&digits);
        self.valid.0.as_str() <= time && time <= self.valid.1.as_str()
    }

    pub(super) fn verify(&self, method: &str, data: &[u8], signature: &[u8]) -> Option<bool> {
        let hash = hash_of(method)?;
        let (algorithm, key): (&'static dyn VerificationAlgorithm, _) = match (&self.key, hash) {
            (Key::Rsa(key), Hash::Sha1) => (
                &algorithms::RSA_PKCS1_1024_8192_SHA1_FOR_LEGACY_USE_ONLY,
                key,
            ),
            (Key::Rsa(key), Hash::Sha256) => (
                &algorithms::RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY,
                key,
            ),
            (Key::Rsa(key), Hash::Sha384) => (&algorithms::RSA_PKCS1_2048_8192_SHA384, key),
            (Key::Rsa(key), Hash::Sha512) => (
                &algorithms::RSA_PKCS1_1024_8192_SHA512_FOR_LEGACY_USE_ONLY,
                key,
            ),
            (Key::P256(key), Hash::Sha256) => (&algorithms::ECDSA_P256_SHA256_FIXED, key),
            (Key::P384(key), Hash::Sha384) => (&algorithms::ECDSA_P384_SHA384_FIXED, key),
            _ => return None,
        };
        let elliptic = !matches!(self.key, Key::Rsa(_));
        if elliptic == method.contains("rsa-") {
            return Some(false);
        }
        Some(
            UnparsedPublicKey::new(algorithm, key)
                .verify(data, signature)
                .is_ok(),
        )
    }
}

/// The hash in the name of a way to sign or to sum up.
pub(super) fn hash_of(name: &str) -> Option<Hash> {
    let end = name.rsplit(['#', '-']).next()?;
    match end {
        "sha1" => Some(Hash::Sha1),
        "sha256" => Some(Hash::Sha256),
        "sha384" => Some(Hash::Sha384),
        "sha512" => Some(Hash::Sha512),
        _ => None,
    }
}

fn read_key(item: Item<'_>) -> Option<Key> {
    let [kind, bits] = item.items()[..] else {
        return None;
    };
    let kind = kind.items();
    let bits = bits.bits()?.to_vec();
    match kind.first()?.oid()?.as_str() {
        RSA => Some(Key::Rsa(bits)),
        ELLIPTIC => match kind.get(1)?.oid()?.as_str() {
            P256 => Some(Key::P256(bits)),
            P384 => Some(Key::P384(bits)),
            _ => None,
        },
        _ => None,
    }
}

enum Pair {
    Rsa(RsaKeyPair),
    Elliptic(EcdsaKeyPair, bool),
}

/// A certificate with its secret key: what somebody signs with.
pub struct Identity {
    pub certificate: Certificate,
    /// Certificates of those who vouch for it
    pub(super) others: Vec<Vec<u8>>,
    pair: Pair,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Identity")
            .field(&self.certificate.subject)
            .finish()
    }
}

/// Why a file with a certificate cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// It needs a password, or another one.
    Password,
    Other(String),
}

impl From<&str> for KeyError {
    fn from(text: &str) -> Self {
        Self::Other(text.into())
    }
}

impl Identity {
    /// Reads a `.pfx`, `.p12` or `.pem` file.
    pub fn read(bytes: &[u8], password: &str) -> Result<Self, KeyError> {
        let text = std::str::from_utf8(bytes).ok();
        let (certificates, keys) = match text.filter(|t| t.contains("-----BEGIN")) {
            Some(text) => read_pem(text, password)?,
            None => read_pfx(bytes, password)?,
        };
        if keys.is_empty() {
            return Err("There is no secret key in this file, so it cannot sign".into());
        }
        let known: Vec<Certificate> = certificates
            .iter()
            .filter_map(|c| Certificate::read(c))
            .collect();
        for certificate in &known {
            for key in &keys {
                if let Some(pair) = pair_of(key, &certificate.key) {
                    let others = known.iter().filter(|c| c.der != certificate.der);
                    return Ok(Self {
                        certificate: certificate.clone(),
                        others: others.map(|c| c.der.clone()).collect(),
                        pair,
                    });
                }
            }
        }
        if known.is_empty() {
            return Err("There is no certificate in this file".into());
        }
        Err("The secret key is of a kind that Kata cannot sign with (RSA from 2048 bits, or the curves P-256 and P-384)".into())
    }

    /// How signatures are made with it: the name of the way and of the hash
    pub(super) fn method(&self) -> (&'static str, &'static str, Hash) {
        const SHA256: &str = "http://www.w3.org/2001/04/xmlenc#sha256";
        const SHA384: &str = "http://www.w3.org/2001/04/xmldsig-more#sha384";
        match &self.pair {
            Pair::Rsa(_) => (
                "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256",
                SHA256,
                Hash::Sha256,
            ),
            Pair::Elliptic(_, false) => (
                "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256",
                SHA256,
                Hash::Sha256,
            ),
            Pair::Elliptic(_, true) => (
                "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha384",
                SHA384,
                Hash::Sha384,
            ),
        }
    }

    pub(super) fn sign(&self, data: &[u8]) -> Option<Vec<u8>> {
        let random = SystemRandom::new();
        match &self.pair {
            Pair::Rsa(pair) => {
                let mut out = vec![0; pair.public().modulus_len()];
                pair.sign(&algorithms::RSA_PKCS1_SHA256, &random, data, &mut out)
                    .ok()?;
                Some(out)
            }
            Pair::Elliptic(pair, _) => Some(pair.sign(&random, data).ok()?.as_ref().to_vec()),
        }
    }

    /// Makes a certificate that nobody else vouches for. Returns a file with it and its key.
    /// `from` and `to` are given as `YYYYMMDDHHMMSS`.
    pub fn create(name: &str, email: &str, from: &str, to: &str) -> Result<String, KeyError> {
        let failed = || KeyError::from("The certificate could not be made");
        let random = SystemRandom::new();
        let way = &algorithms::ECDSA_P256_SHA256_ASN1_SIGNING;
        let key = EcdsaKeyPair::generate_pkcs8(way, &random).map_err(|_| failed())?;
        let pair = EcdsaKeyPair::from_pkcs8(way, key.as_ref(), &random).map_err(|_| failed())?;
        let mut serial = [0; 16];
        getrandom::fill(&mut serial).map_err(|_| failed())?;
        serial[0] = serial[0] & 0x7F | 0x40;
        let part = |id: &str, tag: u8, text: &str| {
            let pair = wrap(SEQUENCE, &[&oid(id), &wrap(tag, &[text.as_bytes()])]);
            wrap(SET, &[&pair])
        };
        let mut parts = part("2.5.4.3", 0x0C, name);
        if !email.is_empty() && email.is_ascii() {
            parts.extend(part("1.2.840.113549.1.9.1", 0x16, email));
        }
        let owner = wrap(SEQUENCE, &[&parts]);
        let time = |t: &str| wrap(0x18, &[format!("{t}Z").as_bytes()]);
        // Years before 2050 are written with two digits.
        let time = |t: &str| {
            if t < "2050" {
                wrap(0x17, &[format!("{}Z", &t[2..]).as_bytes()])
            } else {
                time(t)
            }
        };
        let valid = wrap(SEQUENCE, &[&time(from), &time(to)]);
        let way = wrap(SEQUENCE, &[&oid("1.2.840.10045.4.3.2")]);
        let kind = wrap(SEQUENCE, &[&oid(ELLIPTIC), &oid(P256)]);
        let bits = wrap(0x03, &[&[0], pair.public_key().as_ref()]);
        let public = wrap(SEQUENCE, &[&kind, &bits]);
        let extension = |id: &str, must: bool, value: &[u8]| {
            let must: &[u8] = if must { &[1, 1, 0xFF] } else { &[] };
            wrap(SEQUENCE, &[&oid(id), must, &wrap(OCTETS, &[value])])
        };
        let uses = [oid("1.3.6.1.4.1.311.10.3.12"), oid("1.3.6.1.5.5.7.3.4")].concat();
        let extensions = wrap(
            SEQUENCE,
            &[
                &extension("2.5.29.19", true, &wrap(SEQUENCE, &[])),
                &extension("2.5.29.15", true, &[0x03, 0x02, 0x06, 0xC0]),
                &extension("2.5.29.37", false, &wrap(SEQUENCE, &[&uses])),
            ],
        );
        let body = wrap(
            SEQUENCE,
            &[
                &wrap(0xA0, &[&integer(&[2])]),
                &integer(&serial),
                &way,
                &owner,
                &valid,
                &owner,
                &public,
                &wrap(0xA3, &[&extensions]),
            ],
        );
        let signature = pair.sign(&random, &body).map_err(|_| failed())?;
        let bits = wrap(0x03, &[&[0], signature.as_ref()]);
        let certificate = wrap(SEQUENCE, &[&body, &way, &bits]);
        Ok(pem("CERTIFICATE", &certificate) + &pem("PRIVATE KEY", key.as_ref()))
    }
}

fn pem(kind: &str, bytes: &[u8]) -> String {
    let text = BASE64.encode(bytes);
    let mut out = format!("-----BEGIN {kind}-----\n");
    for line in text.as_bytes().chunks(64) {
        out.push_str(&String::from_utf8_lossy(line));
        out.push('\n');
    }
    out + &format!("-----END {kind}-----\n")
}

/// The key as something that can sign, if it belongs to the public key.
fn pair_of(key: &[u8], public: &Key) -> Option<Pair> {
    let whole = der::first(key)?.of(SEQUENCE)?;
    let parts = whole.items();
    // Keys without a wrapping are those of the older formats for one kind of key each.
    let inner = match parts.get(1)?.tag {
        SEQUENCE => parts.get(2)?.of(OCTETS)?.content,
        _ => key,
    };
    match public {
        Key::Rsa(wanted) => {
            let pair = RsaKeyPair::from_der(inner).ok()?;
            (pair.public_key().as_ref() == wanted.as_slice()).then_some(Pair::Rsa(pair))
        }
        Key::P256(wanted) | Key::P384(wanted) => {
            let larger = matches!(public, Key::P384(_));
            let (way, size) = if larger {
                (&algorithms::ECDSA_P384_SHA384_FIXED_SIGNING, 48)
            } else {
                (&algorithms::ECDSA_P256_SHA256_FIXED_SIGNING, 32)
            };
            let secret = der::first(inner)?.items().get(1)?.of(OCTETS)?.content;
            let mut full = vec![0; size];
            let start = size.checked_sub(secret.len())?;
            full[start..].copy_from_slice(secret);
            let random = SystemRandom::new();
            let pair =
                EcdsaKeyPair::from_private_key_and_public_key(way, &full, wanted, &random).ok()?;
            Some(Pair::Elliptic(pair, larger))
        }
        Key::Unknown => None,
    }
}

type Found = (Vec<Vec<u8>>, Vec<Vec<u8>>);

fn read_pem(text: &str, password: &str) -> Result<Found, KeyError> {
    let (mut certificates, mut keys) = (Vec::new(), Vec::new());
    for part in text.split("-----BEGIN ").skip(1) {
        let Some((kind, rest)) = part.split_once("-----") else {
            continue;
        };
        let body = rest.split("-----END").next().unwrap_or("");
        if body.contains("Proc-Type") {
            return Err(
                "The key has a password in an old format. Save it as a .pfx file instead".into(),
            );
        }
        let plain: String = body.chars().filter(|c| !c.is_whitespace()).collect();
        let Ok(bytes) = BASE64.decode(plain) else {
            continue;
        };
        match kind {
            "CERTIFICATE" => certificates.push(bytes),
            "PRIVATE KEY" | "RSA PRIVATE KEY" | "EC PRIVATE KEY" => keys.push(bytes),
            "ENCRYPTED PRIVATE KEY" => keys.push(open_key(&bytes, password)?),
            _ => {}
        }
    }
    Ok((certificates, keys))
}

/// A key that is locked with a password
fn open_key(bytes: &[u8], password: &str) -> Result<Vec<u8>, KeyError> {
    let damaged = || KeyError::from("The key is damaged");
    let whole = der::first(bytes).ok_or_else(damaged)?;
    let [way, data] = whole.items()[..] else {
        return Err(damaged());
    };
    let open = unlock(way, data.content, password)?;
    // The wrong password now and then gives something that only looks right.
    let is_key = der::first(&open).is_some_and(|k| k.tag == SEQUENCE && k.items().len() >= 3);
    if is_key {
        Ok(open)
    } else {
        Err(KeyError::Password)
    }
}

fn mac<D: hmac::digest::KeyInit + Mac>(key: &[u8], data: &[&[u8]]) -> Vec<u8> {
    let Ok(mut mac) = <D as Mac>::new_from_slice(key) else {
        return Vec::new();
    };
    for part in data {
        mac.update(part);
    }
    mac.finalize().into_bytes().to_vec()
}

fn mac_with(hash: Hash, key: &[u8], data: &[&[u8]]) -> Vec<u8> {
    match hash {
        Hash::Sha1 => mac::<Hmac<Sha1>>(key, data),
        Hash::Sha256 => mac::<Hmac<Sha256>>(key, data),
        Hash::Sha384 => mac::<Hmac<Sha384>>(key, data),
        Hash::Sha512 => mac::<Hmac<Sha512>>(key, data),
    }
}

/// Makes a key from a password (PBKDF2).
fn stretch(hash: Hash, password: &[u8], salt: &[u8], rounds: u32, size: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut block = 1_u32;
    while out.len() < size {
        let mut last = mac_with(hash, password, &[salt, &block.to_be_bytes()]);
        let mut sum = last.clone();
        for _ in 1..rounds {
            last = mac_with(hash, password, &[&last]);
            for (a, b) in sum.iter_mut().zip(&last) {
                *a ^= b;
            }
        }
        out.extend(sum);
        block += 1;
    }
    out.truncate(size);
    out
}

/// The older way to make a key from a password (PKCS #12, appendix B).
fn stretch_old(
    hash: Hash,
    password: &[u8],
    salt: &[u8],
    rounds: u32,
    size: usize,
    purpose: u8,
) -> Vec<u8> {
    let block = if matches!(hash, Hash::Sha1 | Hash::Sha256) {
        64
    } else {
        128
    };
    let fill = |bytes: &[u8]| -> Vec<u8> {
        let len = bytes.len().div_ceil(block) * block;
        bytes.iter().copied().cycle().take(len).collect()
    };
    let mut input = [fill(salt), fill(password)].concat();
    let start = vec![purpose; block];
    let mut out = Vec::new();
    while out.len() < size {
        let mut sum = hash.of(&[start.as_slice(), &input].concat());
        for _ in 1..rounds {
            sum = hash.of(&sum);
        }
        let add: Vec<u8> = sum.iter().copied().cycle().take(block).collect();
        for part in input.chunks_mut(block) {
            let mut carry = 1_u16;
            for (a, b) in part.iter_mut().zip(&add).rev() {
                carry += u16::from(*a) + u16::from(*b);
                *a = carry as u8;
                carry >>= 8;
            }
        }
        out.extend(sum);
    }
    out.truncate(size);
    out
}

/// A password as the older way wants it
fn wide(password: &str) -> Vec<u8> {
    let units = password.encode_utf16().chain([0]);
    units.flat_map(u16::to_be_bytes).collect()
}

fn decrypt<C: BlockDecryptMut + KeyIvInit>(
    key: &[u8],
    iv: &[u8],
    data: &[u8],
) -> Result<Vec<u8>, KeyError> {
    let cipher = C::new_from_slices(key, iv).map_err(|_| KeyError::from("The key is damaged"))?;
    let open = cipher.decrypt_padded_vec_mut::<Pkcs7>(data);
    open.map_err(|_| KeyError::Password)
}

/// Opens what is locked with a password.
fn unlock(way: Item<'_>, data: &[u8], password: &str) -> Result<Vec<u8>, KeyError> {
    let damaged = || KeyError::from("The file with the certificate is damaged");
    let unknown = || KeyError::from("The file is locked in a way that Kata does not know");
    let parts = way.items();
    let name = parts.first().and_then(|p| p.oid()).ok_or_else(damaged)?;
    let options = parts.get(1).ok_or_else(damaged)?.items();
    let limit = |n: u32| {
        (1..=MOST_ROUNDS)
            .contains(&n)
            .then_some(n)
            .ok_or_else(damaged)
    };
    if name == "1.2.840.113549.1.5.13" {
        let [from, cipher] = options[..] else {
            return Err(damaged());
        };
        let from = from.items();
        if from.first().and_then(|p| p.oid()).as_deref() != Some("1.2.840.113549.1.5.12") {
            return Err(unknown());
        }
        let from = from.get(1).ok_or_else(damaged)?.items();
        let salt = from
            .first()
            .and_then(|s| s.of(OCTETS))
            .ok_or_else(damaged)?;
        let rounds = limit(from.get(1).and_then(|r| r.small()).ok_or_else(damaged)?)?;
        let hash = from.iter().find(|i| i.tag == SEQUENCE);
        let hash = hash.and_then(|h| h.items().first()?.oid());
        let hash = match hash.as_deref() {
            None | Some("1.2.840.113549.2.7") => Hash::Sha1,
            Some("1.2.840.113549.2.9") => Hash::Sha256,
            Some("1.2.840.113549.2.10") => Hash::Sha384,
            Some("1.2.840.113549.2.11") => Hash::Sha512,
            Some(_) => return Err(unknown()),
        };
        let cipher = cipher.items();
        let iv = cipher
            .get(1)
            .and_then(|i| i.of(OCTETS))
            .ok_or_else(damaged)?;
        let key = |size| stretch(hash, password.as_bytes(), salt.content, rounds, size);
        return match cipher[0].oid().as_deref() {
            Some("2.16.840.1.101.3.4.1.2") => {
                decrypt::<cbc::Decryptor<aes::Aes128>>(&key(16), iv.content, data)
            }
            Some("2.16.840.1.101.3.4.1.22") => {
                decrypt::<cbc::Decryptor<aes::Aes192>>(&key(24), iv.content, data)
            }
            Some("2.16.840.1.101.3.4.1.42") => {
                decrypt::<cbc::Decryptor<aes::Aes256>>(&key(32), iv.content, data)
            }
            Some("1.2.840.113549.3.7") => {
                decrypt::<cbc::Decryptor<des::TdesEde3>>(&key(24), iv.content, data)
            }
            _ => Err(unknown()),
        };
    }
    let salt = options
        .first()
        .and_then(|s| s.of(OCTETS))
        .ok_or_else(damaged)?;
    let rounds = limit(options.get(1).and_then(|r| r.small()).ok_or_else(damaged)?)?;
    let make = |size, purpose| {
        stretch_old(
            Hash::Sha1,
            &wide(password),
            salt.content,
            rounds,
            size,
            purpose,
        )
    };
    let iv = make(8, 2);
    match name.as_str() {
        "1.2.840.113549.1.12.1.3" => {
            decrypt::<cbc::Decryptor<des::TdesEde3>>(&make(24, 1), &iv, data)
        }
        "1.2.840.113549.1.12.1.5" => decrypt::<cbc::Decryptor<rc2::Rc2>>(&make(16, 1), &iv, data),
        "1.2.840.113549.1.12.1.6" => {
            use aes::cipher::InnerIvInit;
            let cipher = rc2::Rc2::new_with_eff_key_len(&make(5, 1), 40);
            let iv = aes::cipher::Iv::<cbc::Decryptor<rc2::Rc2>>::clone_from_slice(&iv);
            let open = cbc::Decryptor::inner_iv_init(cipher, &iv);
            let open = open.decrypt_padded_vec_mut::<Pkcs7>(data);
            open.map_err(|_| KeyError::Password)
        }
        _ => Err(unknown()),
    }
}

fn read_pfx(bytes: &[u8], password: &str) -> Result<Found, KeyError> {
    const DATA: &str = "1.2.840.113549.1.7.1";
    const LOCKED: &str = "1.2.840.113549.1.7.6";
    let damaged = || KeyError::from("This is not a file with a certificate and its key");
    let whole = der::first(bytes)
        .and_then(|w| w.of(SEQUENCE))
        .ok_or_else(damaged)?;
    let parts = whole.items();
    let content = |item: Item<'_>| -> Option<(String, Vec<u8>)> {
        let parts = item.items();
        let inner = der::first(parts.get(1)?.content)?;
        Some((parts.first()?.oid()?, inner.whole.to_vec()))
    };
    let (kind, safe) = parts
        .get(1)
        .copied()
        .and_then(content)
        .ok_or_else(damaged)?;
    let safe = der::first(&safe)
        .and_then(|s| s.of(OCTETS))
        .ok_or_else(damaged)?;
    if kind != DATA {
        return Err(damaged());
    }
    if let Some(check) = parts.get(2) {
        let check = check.items();
        let [sum, salt, ..] = check[..] else {
            return Err(damaged());
        };
        let rounds = check.get(2).and_then(|r| r.small()).unwrap_or(1);
        let [way, wanted] = sum.items()[..] else {
            return Err(damaged());
        };
        let way = way.items().first().and_then(|w| w.oid());
        let (hash, size) = match way.as_deref() {
            Some("1.3.14.3.2.26") => (Hash::Sha1, 20),
            Some("2.16.840.1.101.3.4.2.1") => (Hash::Sha256, 32),
            Some("2.16.840.1.101.3.4.2.2") => (Hash::Sha384, 48),
            Some("2.16.840.1.101.3.4.2.3") => (Hash::Sha512, 64),
            _ => return Err("The file is locked in a way that Kata does not know".into()),
        };
        if !(1..=MOST_ROUNDS).contains(&rounds) {
            return Err(damaged());
        }
        // Without a password there may be an empty one or none at all.
        let tries: &[Vec<u8>] = &if password.is_empty() {
            vec![wide(""), Vec::new()]
        } else {
            vec![wide(password)]
        };
        let fits = tries.iter().any(|password| {
            let key = stretch_old(hash, password, salt.content, rounds, size, 3);
            mac_with(hash, &key, &[safe.content]) == wanted.content
        });
        if !fits {
            return Err(KeyError::Password);
        }
    }
    let (mut certificates, mut keys) = (Vec::new(), Vec::new());
    for part in der::first(safe.content).ok_or_else(damaged)?.items() {
        let (kind, inner) = content(part).ok_or_else(damaged)?;
        let inner = der::first(&inner).ok_or_else(damaged)?;
        let bags = match kind.as_str() {
            DATA => inner.content.to_vec(),
            LOCKED => {
                let locked = inner.items();
                let locked = locked.get(1).ok_or_else(damaged)?.items();
                let [_, way, data] = locked[..] else {
                    return Err(damaged());
                };
                unlock(way, data.content, password)?
            }
            _ => continue,
        };
        for bag in der::first(&bags).ok_or_else(damaged)?.items() {
            let Some((kind, value)) = content(bag) else {
                continue;
            };
            match kind.as_str() {
                "1.2.840.113549.1.12.10.1.1" => keys.push(value),
                "1.2.840.113549.1.12.10.1.2" => keys.push(open_key(&value, password)?),
                "1.2.840.113549.1.12.10.1.3" => {
                    let inner = der::first(&value).map(Item::items).unwrap_or_default();
                    let wrapped = inner.get(1).and_then(|w| der::first(w.content));
                    if let Some(bytes) = wrapped.and_then(|w| w.of(OCTETS)) {
                        certificates.push(bytes.content.to_vec());
                    }
                }
                _ => {}
            }
        }
    }
    Ok((certificates, keys))
}
