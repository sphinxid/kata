//! Signatures of documents (ECMA-376 part 2, and what Office adds to that): made with the key of a
//! certificate, and checked when a file is opened.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use zip::write::SimpleFileOptions;

mod canonical;
mod certificate;
mod der;
mod picture;

pub use certificate::{Certificate, Identity, KeyError};
pub use picture::metafile;

use kata_model::{DocSignature, Document, SignatureState};

use crate::OoxmlError;
use crate::xml_tree::Node;
use canonical::{Wanted, canonical};
use certificate::hash_of;

const C14N: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
const C14N_ONLY: &str = "http://www.w3.org/2001/10/xml-exc-c14n#";
const DSIG: &str = "http://www.w3.org/2000/09/xmldsig#";
const PACKAGE_SIGNATURE: &str = "http://schemas.openxmlformats.org/package/2006/digital-signature";
const RELATIONS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const BY_RELATION: &str = "http://schemas.openxmlformats.org/package/2006/RelationshipTransform";
const ORIGIN: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin";
const TO_SIGNATURE: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/signature";
const ORIGIN_TYPE: &str = "application/vnd.openxmlformats-package.digital-signature-origin";
const SIGNATURE_TYPE: &str =
    "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml";
const XADES: &str = "http://uri.etsi.org/01903/v1.3.2#";
const SIGNED_PROPERTIES: &str = "http://uri.etsi.org/01903#SignedProperties";
const OFFICE: &str = "http://schemas.microsoft.com/office/2006/digsig";
const FOLDER: &str = "_xmlsignatures/";

/// What somebody says when signing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signing {
    /// The line that is signed on, as `{…}`
    pub line: Option<String>,
    /// The typed name
    pub text: String,
    pub comments: String,
    /// Now, as `2026-12-31T10:00:00Z`
    pub time: String,
    /// Pictures of the line as it looks with a good signature and with a broken one (EMF)
    pub pictures: Option<(Vec<u8>, Vec<u8>)>,
}

/// Whether what was signed is still the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Valid,
    /// The document was changed since then.
    Changed,
    /// The signature is damaged, or made in a way that is not known.
    Broken(String),
}

/// A signature in a file
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub signing: Signing,
    pub certificate: Certificate,
    pub state: State,
    /// Parts of the document came after the signature and are not signed.
    pub is_partial: bool,
}

type Parts = BTreeMap<String, Vec<u8>>;

fn failed(what: impl Into<String>) -> OoxmlError {
    OoxmlError::Xml(what.into())
}

fn read_parts(bytes: &[u8]) -> Result<Parts, OoxmlError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut parts = Parts::new();
    for n in 0..archive.len() {
        let mut file = archive.by_index(n)?;
        if file.is_dir() {
            continue;
        }
        let name = file.name()?.trim_start_matches('/').to_string();
        let mut data = Vec::new();
        file.by_ref().take(1 << 30).read_to_end(&mut data)?;
        if parts.insert(name, data).is_some() {
            return Err(failed("a part is there twice"));
        }
    }
    Ok(parts)
}

fn text_of(parts: &Parts, name: &str) -> Option<String> {
    String::from_utf8(parts.get(name)?.clone()).ok()
}

/// The kinds of content of all parts
struct Kinds {
    by_end: BTreeMap<String, String>,
    by_name: BTreeMap<String, String>,
}

impl Kinds {
    fn read(parts: &Parts) -> Option<Self> {
        let xml = text_of(parts, "[Content_Types].xml")?;
        let root = Node::parse(&xml, "Types", &[])?;
        let mut kinds = Self {
            by_end: BTreeMap::new(),
            by_name: BTreeMap::new(),
        };
        for node in &root.children {
            let kind = node.attr("ContentType").unwrap_or_default().to_string();
            if let Some(end) = node.attr("Extension") {
                kinds.by_end.insert(end.to_lowercase(), kind);
            } else if let Some(name) = node.attr("PartName") {
                let name = name.trim_start_matches('/').to_string();
                kinds.by_name.insert(name, kind);
            }
        }
        Some(kinds)
    }

    fn of(&self, name: &str) -> &str {
        let end = name.rsplit_once('.').map_or("", |n| n.1).to_lowercase();
        let found = self.by_name.get(name).or_else(|| self.by_end.get(&end));
        found.map_or("", String::as_str)
    }
}

/// Parts that change without the document changing, and signatures themselves
fn is_left_out(name: &str) -> bool {
    name == "[Content_Types].xml" || name.starts_with("docProps/") || name.starts_with(FOLDER)
}

/// Relationships to such parts
fn is_loose(kind: &str) -> bool {
    let end = kind.rsplit('/').next().unwrap_or("");
    kind == ORIGIN
        || matches!(
            end,
            "extended-properties" | "core-properties" | "custom-properties" | "thumbnail"
        )
}

/// Those relationships of a part that are signed, in the one form in which they are.
fn relations(xml: &str, wanted: &dyn Fn(&str, &str) -> bool) -> Option<(String, Vec<String>)> {
    let root = Node::parse(xml, "Relationships", &[])?;
    let mut list = BTreeMap::new();
    for node in root.children.iter().filter(|n| n.name == "Relationship") {
        let (id, kind) = (node.attr("Id")?, node.attr("Type")?);
        if wanted(id, kind) {
            let mode = node.attr("TargetMode").unwrap_or("Internal");
            list.insert(id.to_string(), (node.attr("Target")?, mode, kind));
        }
    }
    let mut out = format!("<Relationships xmlns=\"{RELATIONS}\">");
    for (id, (target, mode, kind)) in &list {
        let _ = write!(out, "<Relationship");
        for (name, value) in [
            ("Id", id.as_str()),
            ("Target", target),
            ("TargetMode", mode),
            ("Type", kind),
        ] {
            let _ = write!(out, " {name}=\"{}\"", canonical_value(value));
        }
        out.push_str("></Relationship>");
    }
    out.push_str("</Relationships>");
    Some((out, list.into_keys().collect()))
}

fn canonical_value(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
    out
}

fn canonical_text(value: &str) -> String {
    let value = value.replace('&', "&amp;").replace('<', "&lt;");
    value.replace('>', "&gt;").replace('\r', "&#xD;")
}

/// A name of a part as it stands in an address
fn address(name: &str) -> String {
    let mut out = String::from("/");
    for byte in name.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'/'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'!'
            | b'$'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'='
            | b':'
            | b'@'
            | b'%' => out.push(char::from(byte)),
            other => {
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

fn part_of(address: &str) -> String {
    let bytes = address.trim_start_matches('/').as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        let byte = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(byte.unwrap_or(bytes[at]));
        at += if byte.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_rels(name: &str) -> bool {
    // The main one is called `.rels` and nothing else, which is no extension for `Path`.
    name.to_ascii_lowercase().ends_with(".rels")
}

fn has_gaps(xml: &[u8]) -> bool {
    close(&String::from_utf8_lossy(xml)).len() != xml.len()
}

/// Takes out the white space between elements.
fn close(xml: &str) -> String {
    let mut out = String::new();
    for (n, part) in xml.split('>').enumerate() {
        if n > 0 {
            out.push('>');
        }
        let start = part.trim_start();
        out.push_str(if start.starts_with('<') || start.is_empty() {
            start
        } else {
            part
        });
    }
    out
}

/// The same file with relationships in one line, as Word writes them. Programs that use the
/// library `xmlsec` do not find signatures good that are about others.
fn without_gaps(bytes: &[u8]) -> Result<Vec<u8>, OoxmlError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for n in 0..archive.len() {
        let name = archive.by_index_raw(n)?.name()?.into_owned();
        if !is_rels(&name) {
            out.raw_copy_file(archive.by_index_raw(n)?)?;
            continue;
        }
        let mut data = Vec::new();
        archive.by_index(n)?.read_to_end(&mut data)?;
        out.start_file(name, SimpleFileOptions::default())?;
        out.write_all(close(&String::from_utf8_lossy(&data)).as_bytes())?;
    }
    Ok(out.finish()?.into_inner())
}

/// Signs a finished file. Signatures that are in it stay.
pub fn sign_package(
    bytes: &[u8],
    identity: &Identity,
    signing: &Signing,
) -> Result<Vec<u8>, OoxmlError> {
    let parts = read_parts(bytes)?;
    if !parts.keys().any(|n| n.starts_with(FOLDER))
        && parts.iter().any(|(n, d)| is_rels(n) && has_gaps(d))
    {
        return sign_package(&without_gaps(bytes)?, identity, signing);
    }
    let kinds = Kinds::read(&parts).ok_or_else(|| failed("this is not an Office document"))?;
    let (method, summing, hash) = identity.method();
    let sum = |bytes: &[u8]| BASE64.encode(hash.of(bytes));
    let mut manifest = String::from("<Manifest>");
    for (name, data) in parts.iter().filter(|(n, _)| !is_left_out(n)) {
        let _ = write!(
            manifest,
            "<Reference URI=\"{}?ContentType={}\">",
            canonical_value(&address(name)),
            canonical_value(kinds.of(name))
        );
        let sum = if is_rels(name) {
            let xml = String::from_utf8_lossy(data);
            let (form, ids) = relations(&xml, &|_, kind| !is_loose(kind))
                .ok_or_else(|| failed(format!("{name} is damaged")))?;
            let _ = write!(
                manifest,
                "<Transforms><Transform Algorithm=\"{BY_RELATION}\">"
            );
            for id in ids {
                let _ = write!(
                    manifest,
                    "<mdssi:RelationshipReference xmlns:mdssi=\"{PACKAGE_SIGNATURE}\" SourceId=\"{}\"></mdssi:RelationshipReference>",
                    canonical_value(&id)
                );
            }
            let _ = write!(
                manifest,
                "</Transform><Transform Algorithm=\"{C14N}\"></Transform></Transforms>"
            );
            sum(form.as_bytes())
        } else {
            sum(data)
        };
        let _ = write!(
            manifest,
            "<DigestMethod Algorithm=\"{summing}\"></DigestMethod><DigestValue>{sum}</DigestValue></Reference>"
        );
    }
    manifest.push_str("</Manifest>");
    let time = canonical_text(&signing.time);
    // Each object as it is signed. Only the first element says which language its names are from.
    let object = |id: &str, inner: &str| {
        (
            format!("<Object xmlns=\"{DSIG}\" Id=\"{id}\">{inner}</Object>"),
            format!("<Object Id=\"{id}\">{inner}</Object>"),
        )
    };
    let package = format!(
        "{manifest}<SignatureProperties><SignatureProperty Id=\"idSignatureTime\" Target=\"#idPackageSignature\"><mdssi:SignatureTime xmlns:mdssi=\"{PACKAGE_SIGNATURE}\"><mdssi:Format>YYYY-MM-DDThh:mm:ssTZD</mdssi:Format><mdssi:Value>{time}</mdssi:Value></mdssi:SignatureTime></SignatureProperty></SignatureProperties>"
    );
    let line = signing.line.as_deref().unwrap_or("");
    let office = format!(
        "<SignatureProperties><SignatureProperty Id=\"idOfficeV1Details\" Target=\"#idPackageSignature\"><SignatureInfoV1 xmlns=\"{OFFICE}\"><SetupID>{}</SetupID><SignatureText>{}</SignatureText><SignatureImage></SignatureImage><SignatureComments>{}</SignatureComments><WindowsVersion>10.0</WindowsVersion><OfficeVersion>16.0</OfficeVersion><ApplicationVersion>16.0</ApplicationVersion><Monitors>1</Monitors><HorizontalResolution>1920</HorizontalResolution><VerticalResolution>1080</VerticalResolution><ColorDepth>32</ColorDepth><SignatureProviderId>{{00000000-0000-0000-0000-000000000000}}</SignatureProviderId><SignatureProviderUrl></SignatureProviderUrl><SignatureProviderDetails>9</SignatureProviderDetails><SignatureType>{}</SignatureType></SignatureInfoV1></SignatureProperty></SignatureProperties>",
        canonical_text(line),
        canonical_text(&signing.text),
        canonical_text(&signing.comments),
        if line.is_empty() { 1 } else { 2 }
    );
    let own = &identity.certificate;
    let properties = format!(
        "<xd:SignedSignatureProperties><xd:SigningTime>{time}</xd:SigningTime><xd:SigningCertificate><xd:Cert><xd:CertDigest><DigestMethod Algorithm=\"{summing}\"></DigestMethod><DigestValue>{}</DigestValue></xd:CertDigest><xd:IssuerSerial><X509IssuerName>{}</X509IssuerName><X509SerialNumber>{}</X509SerialNumber></xd:IssuerSerial></xd:Cert></xd:SigningCertificate><xd:SignaturePolicyIdentifier><xd:SignaturePolicyImplied></xd:SignaturePolicyImplied></xd:SignaturePolicyIdentifier></xd:SignedSignatureProperties>",
        sum(&own.der),
        canonical_text(&own.issuer_name),
        own.serial
    );
    let signed_properties = format!(
        "<xd:SignedProperties xmlns=\"{DSIG}\" xmlns:xd=\"{XADES}\" Id=\"idSignedProperties\">{properties}</xd:SignedProperties>"
    );
    let mut objects = vec![
        ("idPackageObject", object("idPackageObject", &package)),
        ("idOfficeObject", object("idOfficeObject", &office)),
    ];
    if let Some((valid, broken)) = signing.pictures.as_ref().filter(|_| !line.is_empty()) {
        for (id, picture) in [("idValidSigLnImg", valid), ("idInvalidSigLnImg", broken)] {
            objects.push((id, object(id, &BASE64.encode(picture))));
        }
    }
    let mut references = String::new();
    let mut refer = |id: &str, kind: &str, transforms: &str, sum: String| {
        let _ = write!(
            references,
            "<Reference Type=\"{kind}\" URI=\"#{id}\">{transforms}<DigestMethod Algorithm=\"{summing}\"></DigestMethod><DigestValue>{sum}</DigestValue></Reference>"
        );
    };
    let of_object = format!("{DSIG}Object");
    for (id, (signed, _)) in &objects[..2] {
        refer(id, &of_object, "", sum(signed.as_bytes()));
    }
    let as_is = format!("<Transforms><Transform Algorithm=\"{C14N}\"></Transform></Transforms>");
    refer(
        "idSignedProperties",
        SIGNED_PROPERTIES,
        &as_is,
        sum(signed_properties.as_bytes()),
    );
    for (id, (signed, _)) in &objects[2..] {
        refer(id, &of_object, "", sum(signed.as_bytes()));
    }
    let info = format!(
        "<CanonicalizationMethod Algorithm=\"{C14N}\"></CanonicalizationMethod><SignatureMethod Algorithm=\"{method}\"></SignatureMethod>{references}</SignedInfo>"
    );
    let signature = identity
        .sign(format!("<SignedInfo xmlns=\"{DSIG}\">{info}").as_bytes())
        .ok_or_else(|| failed("the certificate cannot sign"))?;
    let mut certificates = String::new();
    for one in std::iter::once(&own.der).chain(&identity.others) {
        let one = BASE64.encode(one);
        let _ = write!(certificates, "<X509Certificate>{one}</X509Certificate>");
    }
    let written: String = objects.iter().map(|(_, o)| o.1.as_str()).collect();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Signature xmlns=\"{DSIG}\" Id=\"idPackageSignature\"><SignedInfo>{info}<SignatureValue>{}</SignatureValue><KeyInfo><X509Data>{certificates}</X509Data></KeyInfo>{written}<Object><xd:QualifyingProperties xmlns:xd=\"{XADES}\" Target=\"#idPackageSignature\"><xd:SignedProperties Id=\"idSignedProperties\">{properties}</xd:SignedProperties></xd:QualifyingProperties></Object></Signature>",
        BASE64.encode(signature)
    );
    add_signature(bytes, &parts, &xml)
}

fn before_end(xml: &str, end: &str, new: &str) -> Option<String> {
    let at = xml.rfind(end)?;
    Some(format!("{}{new}{}", &xml[..at], &xml[at..]))
}

/// Puts a signature into a file. All other parts stay byte for byte.
fn add_signature(bytes: &[u8], parts: &Parts, xml: &str) -> Result<Vec<u8>, OoxmlError> {
    let damaged = || failed("the document is damaged");
    let mut names = (1..).map(|n| format!("sig{n}.xml"));
    let name = names.find(|n| !parts.contains_key(&format!("{FOLDER}{n}")));
    let name = name.ok_or_else(damaged)?;
    let mut new = Parts::new();
    new.insert(format!("{FOLDER}{name}"), xml.as_bytes().to_vec());
    let relation = |id: &str, kind: &str, target: &str| {
        format!("<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"/>")
    };
    let free = |xml: &str| {
        let mut ids = (1..).map(|n| format!("rId{n}"));
        let id = ids.find(|id| !xml.contains(&format!("\"{id}\"")));
        id.unwrap_or_default()
    };
    let mut types = text_of(parts, "[Content_Types].xml").ok_or_else(damaged)?;
    let origin = format!("{FOLDER}origin.sigs");
    let links = format!("{FOLDER}_rels/origin.sigs.rels");
    if !parts.contains_key(&origin) {
        new.insert(origin, Vec::new());
        let top = text_of(parts, "_rels/.rels").ok_or_else(damaged)?;
        let link = relation(&free(&top), ORIGIN, "_xmlsignatures/origin.sigs");
        let top = before_end(&top, "</Relationships>", &link).ok_or_else(damaged)?;
        new.insert("_rels/.rels".into(), top.into_bytes());
    }
    let old = text_of(parts, &links).unwrap_or_else(|| {
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{RELATIONS}\"></Relationships>")
    });
    let link = relation(&free(&old), TO_SIGNATURE, &name);
    let all = before_end(&old, "</Relationships>", &link).ok_or_else(damaged)?;
    new.insert(links, all.into_bytes());
    let mut added = String::new();
    if !types.contains(ORIGIN_TYPE) {
        // Kinds by their ending come before those of single parts.
        let at = types.find("<Default").or_else(|| types.find("<Override"));
        let at = at.ok_or_else(damaged)?;
        types.insert_str(
            at,
            &format!("<Default Extension=\"sigs\" ContentType=\"{ORIGIN_TYPE}\"/>"),
        );
    }
    let _ = write!(
        added,
        "<Override PartName=\"/{FOLDER}{name}\" ContentType=\"{SIGNATURE_TYPE}\"/>"
    );
    let types = before_end(&types, "</Types>", &added).ok_or_else(damaged)?;
    new.insert("[Content_Types].xml".into(), types.into_bytes());

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for n in 0..archive.len() {
        let file = archive.by_index_raw(n)?;
        let name = file.name()?.into_owned();
        match new.remove(&name) {
            Some(data) => {
                out.start_file(name, options)?;
                out.write_all(&data)?;
            }
            None => out.raw_copy_file(file)?,
        }
    }
    for (name, data) in new {
        out.start_file(name, options)?;
        out.write_all(&data)?;
    }
    Ok(out.finish()?.into_inner())
}

/// What a document shows of its signatures.
pub(crate) fn note_signatures(doc: &mut Document, bytes: &[u8]) {
    let signatures = read_signatures(bytes);
    if signatures.is_empty() {
        return;
    }
    let about = |s: Signature| DocSignature {
        in_time: s.certificate.covers(&s.signing.time),
        self_made: s.certificate.is_self_made(),
        signer: s.certificate.subject,
        issuer: s.certificate.issuer,
        line: s.signing.line,
        text: s.signing.text,
        comments: s.signing.comments,
        time: s.signing.time,
        state: match s.state {
            State::Valid => SignatureState::Valid,
            State::Changed => SignatureState::Changed,
            State::Broken(why) => SignatureState::Broken(why),
        },
        is_partial: s.is_partial,
    };
    let list = signatures.into_iter().map(about).collect();
    doc.note_signatures(list, bytes.to_vec());
}

/// Signs a document. What is signed is the file that is returned; the document takes note of it.
pub fn sign_document(
    doc: &mut Document,
    identity: &Identity,
    signing: &Signing,
) -> Result<Vec<u8>, OoxmlError> {
    let bytes = crate::write_docx_bytes(doc)?;
    let signed = sign_package(&bytes, identity, signing)?;
    note_signatures(doc, &signed);
    Ok(signed)
}

/// All signatures of a file, each checked.
pub fn read_signatures(bytes: &[u8]) -> Vec<Signature> {
    // Most files have none, and that is seen quickly.
    let none = zip::ZipArchive::new(Cursor::new(bytes)).map(|a| {
        !a.file_names()
            .filter_map(Result::ok)
            .any(|n| n.starts_with(FOLDER))
    });
    if none.unwrap_or(true) {
        return Vec::new();
    }
    let Ok(parts) = read_parts(bytes) else {
        return Vec::new();
    };
    let kinds = Kinds::read(&parts);
    let own = |n: &&String| {
        let kind = kinds.as_ref().map_or("", |k| k.of(n));
        n.starts_with(FOLDER) && kind == SIGNATURE_TYPE
    };
    let names: Vec<&String> = parts.keys().filter(own).collect();
    names
        .into_iter()
        .filter_map(|name| check(&text_of(&parts, name)?, &parts))
        .collect()
}

fn check(xml: &str, parts: &Parts) -> Option<Signature> {
    let root = Node::parse(xml, "Signature", &[])?;
    let certificates = root.at(&["KeyInfo", "X509Data"]);
    let certificates = certificates
        .map(|d| d.children.iter())
        .into_iter()
        .flatten();
    let read = |node: &Node<'_>| {
        let text: String = node.text.split_whitespace().collect();
        Certificate::read(&BASE64.decode(text).ok()?)
    };
    let known: Vec<Certificate> = certificates
        .filter(|n| n.name == "X509Certificate")
        .filter_map(read)
        .collect();
    let text = |name: &str| root.find(name).map(|n| n.text.clone()).unwrap_or_default();
    let line = Some(text("SetupID")).filter(|t| !t.trim().is_empty());
    let time = root.find("SigningTime").map(|n| n.text.trim().to_string());
    let time = time.or_else(|| {
        Some(
            root.find("SignatureTime")?
                .find("Value")?
                .text
                .trim()
                .into(),
        )
    });
    let signing = Signing {
        line,
        text: text("SignatureText"),
        comments: text("SignatureComments"),
        time: time.unwrap_or_default(),
        pictures: None,
    };
    let result = verify(xml, &root, &known, parts);
    let (state, certificate, is_partial) = match result {
        Ok((certificate, state, partial)) => (state, certificate, partial),
        Err(why) => (
            State::Broken(why.into()),
            known.into_iter().next().unwrap_or_default(),
            false,
        ),
    };
    Some(Signature {
        signing,
        certificate,
        state,
        is_partial,
    })
}

fn value(node: &Node<'_>, name: &str) -> Option<Vec<u8>> {
    let text: String = node.child(name)?.text.split_whitespace().collect();
    BASE64.decode(text).ok()
}

/// Writes an element the way a list of transforms asks for.
fn transformed(xml: &str, wanted: Wanted<'_>, transforms: &[&Node<'_>]) -> Option<String> {
    let mut form = (None, false);
    for transform in transforms {
        let name = transform.attr("Algorithm")?;
        let (base, comments) = match name.strip_suffix("WithComments") {
            Some(base) => (base.trim_end_matches('#'), true),
            None => (name.trim_end_matches('#'), false),
        };
        form = match base {
            C14N => (None, comments),
            base if base == C14N_ONLY.trim_end_matches('#') => {
                let listed = transform.child("InclusiveNamespaces");
                let listed = listed.and_then(|l| l.attr("PrefixList")).unwrap_or("");
                (
                    Some(listed.split_whitespace().collect::<Vec<_>>()),
                    comments,
                )
            }
            _ => return None,
        };
    }
    canonical(xml, wanted, form.0.as_deref(), form.1)
}

fn verify(
    xml: &str,
    root: &Node<'_>,
    known: &[Certificate],
    parts: &Parts,
) -> Result<(Certificate, State, bool), &'static str> {
    const DAMAGED: &str = "The signature is damaged";
    const UNKNOWN: &str = "The signature is made in a way that Kata does not know";
    let info = root.child("SignedInfo").ok_or(DAMAGED)?;
    let way = info.child("CanonicalizationMethod").ok_or(DAMAGED)?;
    let signed = transformed(xml, Wanted::Named("SignedInfo"), &[way]).ok_or(UNKNOWN)?;
    let method = info
        .child("SignatureMethod")
        .and_then(|m| m.attr("Algorithm"));
    let method = method.ok_or(DAMAGED)?;
    let signature = value(root, "SignatureValue").ok_or(DAMAGED)?;
    if known.is_empty() {
        return Err("The certificate of the signature is missing");
    }
    let results: Vec<Option<bool>> = known
        .iter()
        .map(|c| c.verify(method, signed.as_bytes(), &signature))
        .collect();
    let Some(at) = results.iter().position(|r| *r == Some(true)) else {
        let unknown = results.iter().all(Option::is_none);
        return Err(if unknown { UNKNOWN } else { DAMAGED });
    };
    let sum_fits = |reference: &Node<'_>, data: &[u8]| -> Option<bool> {
        let hash = reference.child("DigestMethod")?.attr("Algorithm")?;
        Some(hash_of(hash)?.of(data) == value(reference, "DigestValue")?)
    };
    // Things with a name have to be in the signature, and only once.
    let mut objects = Vec::new();
    for reference in info.children.iter().filter(|c| c.name == "Reference") {
        let id = reference.attr("URI").and_then(|u| u.strip_prefix('#'));
        let id = id.ok_or(UNKNOWN)?;
        let named = |quote: char| xml.matches(&format!("Id={quote}{id}{quote}")).count();
        if named('"') + named('\'') != 1 {
            return Err(DAMAGED);
        }
        let transforms = reference
            .child("Transforms")
            .map(|t| t.children.iter().collect());
        let transforms: Vec<&Node<'_>> = transforms.unwrap_or_default();
        let data = transformed(xml, Wanted::Id(id), &transforms).ok_or(UNKNOWN)?;
        if !sum_fits(reference, data.as_bytes()).ok_or(UNKNOWN)? {
            return Err(DAMAGED);
        }
        objects.push(id);
    }
    let is_signed = |node: &&Node<'_>| {
        let id = node
            .attr("Id")
            .or_else(|| node.child("Manifest")?.attr("Id"));
        id.is_some_and(|id| objects.contains(&id))
    };
    let mut all = root
        .children
        .iter()
        .filter(|c| c.name == "Object")
        .filter(is_signed);
    let manifest = all.find_map(|o| o.child("Manifest")).ok_or(DAMAGED)?;
    let mut seen = BTreeSet::new();
    let mut state = State::Valid;
    for reference in manifest.children.iter().filter(|c| c.name == "Reference") {
        let uri = reference.attr("URI").ok_or(DAMAGED)?;
        let (uri, wanted_kind) = uri.split_once("?ContentType=").unwrap_or((uri, ""));
        let name = part_of(uri);
        let Some((name, data)) = parts
            .iter()
            .find(|(n, _)| **n == name)
            .or_else(|| parts.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)))
        else {
            state = State::Changed;
            continue;
        };
        if let Some(kinds) = Kinds::read(parts)
            && !wanted_kind.is_empty()
            && kinds.of(name) != wanted_kind
        {
            state = State::Changed;
        }
        let transforms = reference.child("Transforms").map(|t| t.children.as_slice());
        let transforms = transforms.unwrap_or_default();
        let by_relation = transforms
            .iter()
            .find(|t| t.attr("Algorithm") == Some(BY_RELATION));
        let data = if let Some(chosen) = by_relation {
            let of = |name: &str, attribute: &str| -> Vec<&str> {
                let nodes = chosen.children.iter().filter(|c| c.name == name);
                nodes.filter_map(|c| c.attr(attribute)).collect()
            };
            let ids = of("RelationshipReference", "SourceId");
            let types = of("RelationshipsGroupReference", "SourceType");
            let text = String::from_utf8_lossy(data);
            let found = relations(&text, &|id, kind| {
                ids.contains(&id) || types.contains(&kind)
            });
            let (form, found) = found.ok_or(DAMAGED)?;
            // Links that came later are not signed.
            let (_, all) = relations(&text, &|_, kind| !is_loose(kind)).ok_or(DAMAGED)?;
            if all.iter().all(|id| found.contains(id)) {
                seen.insert(name.clone());
            }
            form.into_bytes()
        } else {
            seen.insert(name.clone());
            if transforms.is_empty() {
                data.clone()
            } else {
                let text = std::str::from_utf8(data).map_err(|_| DAMAGED)?;
                let list: Vec<&Node<'_>> = transforms.iter().collect();
                let form = transformed(text, Wanted::Whole, &list);
                form.ok_or(UNKNOWN)?.into_bytes()
            }
        };
        if !sum_fits(reference, &data).ok_or(UNKNOWN)? {
            state = State::Changed;
        }
    }
    if !seen.contains("word/document.xml") && parts.contains_key("word/document.xml") {
        return Err("The text of the document is not signed");
    }
    let partial = parts.keys().any(|n| !is_left_out(n) && !seen.contains(n));
    Ok((known[at].clone(), state, partial))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: &str = include_str!("../../../../tests/corpus/certificates/new-pfx.txt");
    const OLD: &str = include_str!("../../../../tests/corpus/certificates/old-pfx.txt");
    const CURVE: &str = include_str!("../../../../tests/corpus/certificates/curve-p12.txt");

    fn file(text: &str) -> Vec<u8> {
        BASE64
            .decode(text.split_whitespace().collect::<String>())
            .unwrap()
    }

    fn signing() -> Signing {
        Signing {
            line: Some("{12345678-ABCD-4321-ABCD-123456789ABC}".into()),
            text: "Test & <Signer>".into(),
            comments: "Agreed \"so\"".into(),
            time: "2026-12-31T10:00:00Z".into(),
            pictures: Some((vec![1, 2, 3], vec![4, 5])),
        }
    }

    fn document() -> Vec<u8> {
        let mut doc = kata_model::Document::new_empty();
        doc.media.insert("a b.png".into(), vec![1, 2, 3]);
        crate::write_docx_bytes(&doc).unwrap()
    }

    fn rezip(bytes: &[u8], change: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in read_parts(bytes).unwrap() {
            if let Some(data) = change(&name, data) {
                out.start_file(name, SimpleFileOptions::default()).unwrap();
                out.write_all(&data).unwrap();
            }
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn files_with_certificates_open_with_their_password() {
        for (text, password, name) in [
            (NEW, "secret", "Test Signer"),
            (OLD, "sécret", "Test Signer"),
            (CURVE, "", "Test Curve"),
        ] {
            let identity = Identity::read(&file(text), password).unwrap();
            assert_eq!(identity.certificate.subject, name);
            assert!(identity.certificate.is_self_made());
            assert!(identity.certificate.covers("2027-01-01T00:00:00Z"));
            assert!(!identity.certificate.covers("2010-01-01T00:00:00Z"));
            let wrong = Identity::read(&file(text), "other");
            assert_eq!(wrong.unwrap_err(), KeyError::Password);
        }
        let known = Identity::read(&file(NEW), "secret").unwrap().certificate;
        assert_eq!(
            known.issuer_name,
            "E=test@example.org, CN=Test Signer, O=\"Example, Ltd\", C=ID"
        );
        assert!(matches!(
            Identity::read(b"nothing", ""),
            Err(KeyError::Other(_))
        ));
        let mut damaged = file(NEW);
        damaged.truncate(900);
        assert!(Identity::read(&damaged, "secret").is_err());
    }

    #[test]
    fn a_certificate_can_be_made_here() {
        let text = Identity::create(
            "Zoë Example",
            "zoe@example.org",
            "20261231000000",
            "20561231000000",
        )
        .unwrap();
        let identity = Identity::read(text.as_bytes(), "").unwrap();
        assert_eq!(identity.certificate.subject, "Zoë Example");
        assert_eq!(identity.certificate.valid.0, "20261231000000");
        let signed = sign_package(&document(), &identity, &signing()).unwrap();
        let found = read_signatures(&signed);
        assert_eq!(found[0].state, State::Valid);
    }

    #[test]
    fn signatures_are_good_until_something_changes() {
        for (text, password) in [(NEW, "secret"), (CURVE, "")] {
            let identity = Identity::read(&file(text), password).unwrap();
            let plain = document();
            assert_eq!(read_signatures(&plain).len(), 0);
            let once = sign_package(&plain, &identity, &signing()).unwrap();
            let found = read_signatures(&once);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].state, State::Valid);
            assert!(!found[0].is_partial);
            let wanted = Signing {
                pictures: None,
                ..signing()
            };
            assert_eq!(found[0].signing, wanted);
            assert_eq!(found[0].certificate, identity.certificate);

            // Somebody else signs too.
            let other = Identity::read(&file(NEW), "secret").unwrap();
            let twice = sign_package(&once, &other, &Signing::default()).unwrap();
            let states: Vec<State> = read_signatures(&twice)
                .into_iter()
                .map(|s| s.state)
                .collect();
            assert_eq!(states, [State::Valid, State::Valid]);

            let state = |bytes: &[u8]| read_signatures(bytes)[0].state.clone();
            let changed = rezip(&once, |name, mut data| {
                if name == "word/document.xml" {
                    data.push(b' ');
                }
                Some(data)
            });
            assert_eq!(state(&changed), State::Changed);
            let less = rezip(&once, |name, data| {
                (name != "word/media/a b.png").then_some(data)
            });
            assert_eq!(state(&less), State::Changed);
            for (from, to) in [
                ("Agreed", "Refused"),
                ("2026-12-31", "2027-12-31"),
                ("word/document.xml", "word/settings.xml"),
            ] {
                let forged = rezip(&once, |name, data| {
                    if name.ends_with("sig1.xml") {
                        let text = String::from_utf8(data).unwrap();
                        assert!(text.contains(from));
                        return Some(text.replace(from, to).into_bytes());
                    }
                    Some(data)
                });
                assert!(matches!(state(&forged), State::Broken(_)), "{from}");
            }
            // Something that came later, such as a new link, shows.
            let more = rezip(&once, |name, data| {
                if name == "word/_rels/document.xml.rels" {
                    let text = String::from_utf8(data).unwrap();
                    let new =
                        "<Relationship Id=\"zz\" Type=\"u/image\" Target=\"b\"/></Relationships>";
                    return Some(text.replace("</Relationships>", new).into_bytes());
                }
                Some(data)
            });
            let found = read_signatures(&more);
            assert_eq!(found[0].state, State::Valid);
            assert!(found[0].is_partial);
        }
    }
}
