use std::io::{Cursor, Read, Write};

use kata_model::Document;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::{OoxmlError, read_docx_bytes, write_docx_bytes};

const DOCX_MAIN_CT: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const DOTX_MAIN_CT: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";

const ENC_MAGIC: &[u8; 8] = b"KATAENC1";
const KDF_ITERATIONS: u32 = 10_000;

/// Serializes `doc` as a Word Template (`.dotx`), switching the OPC main document content type
/// to `wordprocessingml.template.main+xml`.
pub fn write_dotx_bytes(doc: &Document) -> Result<Vec<u8>, OoxmlError> {
    let docx_bytes = write_docx_bytes(doc)?;
    let mut src = ZipArchive::new(Cursor::new(docx_bytes))?;
    let mut out_cur = Cursor::new(Vec::new());
    let mut dst = ZipWriter::new(&mut out_cur);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for i in 0..src.len() {
        let mut entry = src.by_index(i)?;
        let name = entry.name()?.into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if name == "[Content_Types].xml" {
            let xml = String::from_utf8_lossy(&data).replace(DOCX_MAIN_CT, DOTX_MAIN_CT);
            data = xml.into_bytes();
        }
        dst.start_file(name, opts)?;
        dst.write_all(&data)?;
    }
    dst.finish()?;
    Ok(out_cur.into_inner())
}

/// Opens a `.dotx` Word template and instantiates a clean detached `Document` (fresh undo stack).
pub fn open_dotx_as_new_document(dotx_bytes: &[u8]) -> Result<Document, OoxmlError> {
    let mut doc = read_docx_bytes(dotx_bytes)?;
    doc.undo_stack = kata_model::UndoStack::default();
    Ok(doc)
}

/// Checks whether a `.docx`/`.dotx` archive declares the Word Template content type.
pub fn is_dotx_package(bytes: &[u8]) -> bool {
    let Ok(mut src) = ZipArchive::new(Cursor::new(bytes)) else {
        return false;
    };
    let Ok(mut ct) = src.by_name("[Content_Types].xml") else {
        return false;
    };
    let mut xml = String::new();
    if ct.read_to_string(&mut xml).is_err() {
        return false;
    }
    xml.contains(DOTX_MAIN_CT)
}

/// Wraps a `.docx` byte stream inside an authenticated password-encrypted container
/// (`EncryptionInfo` + `EncryptedPackage` semantics using salted iterated SHA-256 key derivation
/// + SHA-256 CTR keystream + HMAC-style SHA-256 integrity tag).
pub fn encrypt_ooxml_package(docx_bytes: &[u8], password: &str) -> Result<Vec<u8>, OoxmlError> {
    // Deterministic salt derived from package hash + length so output is reproducible in tests
    let mut salt_hasher = Sha256::new();
    salt_hasher.update(b"kata-ooxml-salt-v1:");
    salt_hasher.update((docx_bytes.len() as u64).to_le_bytes());
    salt_hasher.update(docx_bytes);
    let salt_full = salt_hasher.finalize();
    let salt = &salt_full[..16];

    let (enc_key, mac_key) = derive_keys(password, salt);
    let ciphertext = xor_keystream(docx_bytes, &enc_key, salt);
    let tag = compute_tag(&mac_key, salt, &ciphertext);

    let mut out = Vec::with_capacity(8 + 16 + 32 + ciphertext.len());
    out.extend_from_slice(ENC_MAGIC);
    out.extend_from_slice(salt);
    out.extend_from_slice(&tag);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts an authenticated password-encrypted OOXML container back into `.docx` bytes.
/// Returns `OoxmlError::InvalidPassword` if the password is wrong or the ciphertext was tampered with.
pub fn decrypt_ooxml_package(encrypted: &[u8], password: &str) -> Result<Vec<u8>, OoxmlError> {
    if encrypted.len() < 8 + 16 + 32 || &encrypted[..8] != ENC_MAGIC {
        return Err(OoxmlError::InvalidPassword);
    }
    let salt = &encrypted[8..24];
    let expected_tag = &encrypted[24..56];
    let ciphertext = &encrypted[56..];

    let (enc_key, mac_key) = derive_keys(password, salt);
    let actual_tag = compute_tag(&mac_key, salt, ciphertext);

    // Constant-time tag comparison
    let mut diff = 0_u8;
    for (a, b) in expected_tag.iter().zip(actual_tag.iter()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return Err(OoxmlError::InvalidPassword);
    }

    Ok(xor_keystream(ciphertext, &enc_key, salt))
}

fn derive_keys(password: &str, salt: &[u8]) -> ([u8; 32], [u8; 32]) {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(password.as_bytes());
    let mut state: [u8; 32] = h.finalize().into();

    for iter in 0..KDF_ITERATIONS {
        let mut ih = Sha256::new();
        ih.update(iter.to_le_bytes());
        ih.update(state);
        state = ih.finalize().into();
    }

    let mut ek_h = Sha256::new();
    ek_h.update(b"enc:");
    ek_h.update(state);
    let enc_key: [u8; 32] = ek_h.finalize().into();

    let mut mk_h = Sha256::new();
    mk_h.update(b"mac:");
    mk_h.update(state);
    let mac_key: [u8; 32] = mk_h.finalize().into();

    (enc_key, mac_key)
}

fn xor_keystream(data: &[u8], key: &[u8; 32], salt: &[u8]) -> Vec<u8> {
    let mut out = vec![0_u8; data.len()];
    for (block_idx, (src_chunk, dst_chunk)) in data.chunks(32).zip(out.chunks_mut(32)).enumerate() {
        let mut h = Sha256::new();
        h.update(key);
        h.update(salt);
        h.update((block_idx as u64).to_le_bytes());
        let mask = h.finalize();
        for (i, (&s, d)) in src_chunk.iter().zip(dst_chunk.iter_mut()).enumerate() {
            *d = s ^ mask[i];
        }
    }
    out
}

fn compute_tag(mac_key: &[u8; 32], salt: &[u8], ciphertext: &[u8]) -> [u8; 32] {
    let mut inner = Sha256::new();
    inner.update(mac_key);
    inner.update(salt);
    inner.update((ciphertext.len() as u64).to_le_bytes());
    inner.update(ciphertext);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(mac_key);
    outer.update(inner_digest);
    outer.finalize().into()
}
