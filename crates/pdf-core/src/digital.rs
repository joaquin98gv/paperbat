//! Digital signatures with a certificate: PAdES-compatible signing and verification.
//!
//! Signing appends to the file and never rewrites what is already there, so earlier signatures
//! stay valid.

use crate::annots::{annots_of, pdf_date_now, utc_now};
use crate::edit_in_place::{resolve_obj, standard_width};
use crate::forms_bookmarks::decode_pdf_string;
use crate::page::{displayed_size, displayed_to_user};
use crate::redact::transformed_bbox;
use crate::sign::add_png_image;
use crate::{NormalizedRect, PdfError, Result};
use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{
    CertificateSet, EncapsulatedContentInfo, SignedAttributes, SignedData, SignerIdentifier,
    SignerInfo, SignerInfos,
};
use der::asn1::{Any, ObjectIdentifier, OctetString, SetOfVec};
use der::{Decode, Encode, Sequence};
use lopdf::{
    Dictionary, Document, IncrementalDocument, Object, ObjectId, StringFormat, dictionary,
};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::ops::Range;
use std::path::{Path, PathBuf};
use x509_cert::Certificate;
use x509_cert::attr::Attribute;
use x509_cert::ext::pkix::SubjectKeyIdentifier;
use x509_cert::spki::AlgorithmIdentifierOwned;

const OID_DATA: &str = "1.2.840.113549.1.7.1";
const OID_SIGNED_DATA: &str = "1.2.840.113549.1.7.2";
const OID_CONTENT_TYPE: &str = "1.2.840.113549.1.9.3";
const OID_MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";
const OID_SIGNING_TIME: &str = "1.2.840.113549.1.9.5";
const OID_SIGNING_CERT_V2: &str = "1.2.840.113549.1.9.16.2.47";
const OID_SHA1: &str = "1.3.14.3.2.26";
const OID_SHA256: &str = "2.16.840.1.101.3.4.2.1";
const OID_SHA384: &str = "2.16.840.1.101.3.4.2.2";
const OID_SHA512: &str = "2.16.840.1.101.3.4.2.3";
const OID_RSA: &str = "1.2.840.113549.1.1.1";
const OID_RSA_PSS: &str = "1.2.840.113549.1.1.10";
const OID_EC: &str = "1.2.840.10045.2.1";
const OID_ECDSA_SHA256: &str = "1.2.840.10045.4.3.2";
const OID_P256: &str = "1.2.840.10045.3.1.7";
const OID_P384: &str = "1.3.132.0.34";

fn oid(text: &'static str) -> ObjectIdentifier {
    ObjectIdentifier::new_unwrap(text)
}

fn bad(text: impl Into<String>) -> PdfError {
    PdfError::Signature(text.into())
}

fn der_error(e: der::Error) -> PdfError {
    bad(format!("unreadable certificate or signature ({e})"))
}

/// A certificate that can sign, installed in Windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SigningCertificate {
    /// Fingerprint, to ask for it when signing
    pub id: String,
    pub name: String,
    pub issuer: String,
    /// `YYYY-MM-DD`
    pub valid_until: String,
    pub expired: bool,
}

/// Where the certificate and its private key are.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificateSource {
    /// A `.pfx` or `.p12` file
    File { path: PathBuf, password: String },
    /// Installed in Windows, which may ask for a PIN or a token
    Installed { id: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SignatureOptions {
    pub reason: String,
    pub location: String,
    /// Page and place of the visible signature. Without them it is not drawn.
    pub page: Option<u32>,
    pub rect: Option<NormalizedRect>,
    /// What the visible signature says; `{name}` is the owner of the certificate
    pub lines: Vec<String>,
    /// Drawn signature, shown next to the text
    pub image_png: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureStatus {
    /// What was signed is unchanged
    Valid,
    /// The signed content was altered, or the signature was not made with this certificate
    Broken,
    /// Uses something this program cannot check
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignerTrust {
    /// Issued by an authority Windows trusts
    Trusted,
    /// The issuer is not known to Windows, so the identity is only what the certificate claims
    Unknown,
    /// Issued by its own owner
    SelfSigned,
    /// Not valid at the date of the signature
    Expired,
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignatureInfo {
    pub field: String,
    pub page_number: Option<u32>,
    pub signer: String,
    pub issuer: String,
    /// ISO 8601, as claimed by the signer
    pub date: Option<String>,
    pub reason: String,
    pub location: String,
    pub status: SignatureStatus,
    pub trust: SignerTrust,
    /// Nothing was added to the file after this signature
    pub covers_document: bool,
}

// ---------------------------------------------------------------------------
// Certificates and keys
// ---------------------------------------------------------------------------

/// The most useful name of a subject or issuer.
fn display_name(name: &x509_cert::name::Name) -> String {
    let find = |wanted: &str| {
        name.iter_rdn()
            .flat_map(|rdn| rdn.iter())
            .find(|a| a.oid.to_string() == wanted)
            .and_then(|a| any_text(&a.value))
    };
    // Common name, then organization
    find("2.5.4.3")
        .or_else(|| find("2.5.4.10"))
        .unwrap_or_else(|| name.to_string())
}

fn any_text(value: &Any) -> Option<String> {
    use der::{Tag, Tagged};
    let bytes = value.value();
    match value.tag() {
        Tag::BmpString => {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes(*c))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        _ => Some(match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => bytes.iter().map(|b| *b as char).collect(),
        }),
    }
    .filter(|t| !t.trim().is_empty())
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn valid_range(cert: &Certificate) -> (u64, u64) {
    let v = cert.tbs_certificate().validity();
    (
        v.not_before.to_unix_duration().as_secs(),
        v.not_after.to_unix_duration().as_secs(),
    )
}

fn describe(cert: &Certificate, id: String) -> SigningCertificate {
    let tbs = cert.tbs_certificate();
    SigningCertificate {
        id,
        name: display_name(tbs.subject()),
        issuer: display_name(tbs.issuer()),
        valid_until: tbs.validity().not_after.to_date_time().to_string()[..10].to_string(),
        expired: valid_range(cert).1 < unix_now(),
    }
}

/// Something that can sign, with the certificate that proves whose it is.
struct Signer {
    cert: Certificate,
    /// Intermediate certificates, so that others can follow the chain
    chain: Vec<Certificate>,
    key: Key,
}

enum Key {
    Rsa(Box<rsa::PrivateKey>),
    P256(p256::ecdsa::SigningKey),
    P384(p384::ecdsa::SigningKey),
    #[cfg(windows)]
    Installed(store::InstalledKey),
}

impl Signer {
    fn open(source: &CertificateSource) -> Result<Self> {
        match source {
            CertificateSource::File { path, password } => Self::from_file(path, password),
            #[cfg(windows)]
            CertificateSource::Installed { id } => store::open(id),
            #[cfg(not(windows))]
            CertificateSource::Installed { .. } => {
                Err(bad("installed certificates are only available on Windows"))
            }
        }
    }

    fn from_file(path: &Path, password: &str) -> Result<Self> {
        use p12_keystore::Pkcs12Archive;
        use pkcs8::DecodePrivateKey;
        let bytes = std::fs::read(path)?;
        let archive = Pkcs12Archive::from_pkcs12(&bytes, password)
            .map_err(|_| bad("wrong password, or not a certificate file (.pfx, .p12)"))?;
        let certs: Vec<Certificate> = archive
            .certs
            .iter()
            .filter_map(|c| Certificate::from_der(c.cert.as_der()).ok())
            .collect();
        for found in &archive.keys {
            let der = found.key.as_der();
            let kind = found.key.oid().to_string();
            let unreadable = |_| bad("the private key of the certificate cannot be read");
            let key = if kind == OID_RSA {
                Key::Rsa(Box::new(
                    rsa::PrivateKey::from_pkcs8_der(der).map_err(unreadable)?,
                ))
            } else if let Ok(key) = p256::ecdsa::SigningKey::from_pkcs8_der(der) {
                Key::P256(key)
            } else if let Ok(key) = p384::ecdsa::SigningKey::from_pkcs8_der(der) {
                Key::P384(key)
            } else {
                continue;
            };
            // The certificate of this key is the one that verifies what the key signs
            let probe = key.sign(b"quinti")?;
            let own = certs.iter().position(|c| {
                verify_with(c, &key.algorithm(), oid(OID_SHA256), b"quinti", &probe) == Some(true)
            });
            if let Some(own) = own {
                let mut chain = certs;
                let cert = chain.swap_remove(own);
                return Ok(Self { cert, chain, key });
            }
        }
        Err(bad("the file has no certificate with its private key"))
    }
}

impl Key {
    fn algorithm(&self) -> AlgorithmIdentifierOwned {
        let is_rsa = match self {
            Self::Rsa(_) => true,
            Self::P256(_) | Self::P384(_) => false,
            #[cfg(windows)]
            Self::Installed(key) => key.is_rsa,
        };
        if is_rsa {
            AlgorithmIdentifierOwned {
                oid: oid(OID_RSA),
                parameters: Some(Any::null()),
            }
        } else {
            AlgorithmIdentifierOwned {
                oid: oid(OID_ECDSA_SHA256),
                parameters: None,
            }
        }
    }

    /// Signature of the SHA-256 digest of `message`.
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        use p256::ecdsa::signature::hazmat::PrehashSigner;
        let hash = sha2::Sha256::digest(message);
        let failed = |_| bad("the certificate could not sign");
        match self {
            Self::Rsa(key) => key
                .sign(rsa::Pkcs1v15Sign::new::<sha2::Sha256>(), &hash)
                .map_err(|_| bad("the certificate could not sign")),
            Self::P256(key) => {
                let signature: p256::ecdsa::Signature = key.sign_prehash(&hash).map_err(failed)?;
                Ok(signature.to_der().as_bytes().to_vec())
            }
            Self::P384(key) => {
                let signature: p384::ecdsa::Signature = key.sign_prehash(&hash).map_err(failed)?;
                Ok(signature.to_der().as_bytes().to_vec())
            }
            #[cfg(windows)]
            Self::Installed(key) => key.sign(message),
        }
    }
}

/// Certificates of the current user, through the certificate API of Windows.
#[cfg(windows)]
mod store {
    use super::*;
    use windows::Security::Cryptography::Certificates::{
        Certificate as WinCertificate, CertificateStores, ChainBuildingParameters,
        ChainValidationResult,
    };
    use windows::Security::Cryptography::Core::{
        CryptographicEngine, CryptographicKey, CryptographicPadding, HashAlgorithmNames,
        PersistedKeyProvider,
    };
    use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};

    fn error(e: windows::core::Error) -> PdfError {
        bad(format!(
            "Windows could not use the certificate: {}",
            e.message()
        ))
    }

    fn to_buffer(bytes: &[u8]) -> windows::core::Result<IBuffer> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(bytes)?;
        writer.DetachBuffer()
    }

    fn from_buffer(buffer: &IBuffer) -> windows::core::Result<Vec<u8>> {
        let mut bytes = vec![0; buffer.Length()? as usize];
        DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
        Ok(bytes)
    }

    /// WinRT calls must not run on a thread with another COM model, as the caller's may be.
    fn apart<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
        std::thread::scope(|s| s.spawn(work).join())
            .unwrap_or_else(|_| Err(bad("the certificates of Windows cannot be read")))
    }

    fn installed() -> Result<Vec<(WinCertificate, Certificate, String)>> {
        let all = CertificateStores::FindAllAsync()
            .and_then(|found| found.join())
            .map_err(error)?;
        let mut certs = Vec::new();
        for cert in all {
            if !cert.HasPrivateKey().unwrap_or(false) {
                continue;
            }
            let Some(parsed) = cert
                .GetCertificateBlob()
                .and_then(|blob| from_buffer(&blob))
                .ok()
                .and_then(|der| Certificate::from_der(&der).ok())
            else {
                continue;
            };
            let id = fingerprint(&parsed)?;
            certs.push((cert, parsed, id));
        }
        Ok(certs)
    }

    fn fingerprint(cert: &Certificate) -> Result<String> {
        let digest = sha2::Sha256::digest(cert.to_der().map_err(der_error)?);
        Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
    }

    /// Whether the certificate may be used to sign documents. Windows and other programs keep
    /// their own certificates in the same place.
    fn can_sign(cert: &Certificate) -> bool {
        use x509_cert::ext::pkix::{KeyUsage, KeyUsages};
        match cert.tbs_certificate().get_extension::<KeyUsage>() {
            Ok(Some((_, usage))) => {
                usage.0.contains(KeyUsages::DigitalSignature)
                    || usage.0.contains(KeyUsages::NonRepudiation)
            }
            _ => true,
        }
    }

    pub fn list() -> Result<Vec<SigningCertificate>> {
        apart(|| {
            let mut found: Vec<SigningCertificate> = installed()?
                .into_iter()
                .filter(|(_, cert, _)| can_sign(cert))
                .map(|(_, cert, id)| describe(&cert, id))
                .collect();
            found.sort_by(|a, b| (a.expired, &a.name).cmp(&(b.expired, &b.name)));
            Ok(found)
        })
    }

    pub struct InstalledKey {
        key: CryptographicKey,
        pub is_rsa: bool,
    }

    impl InstalledKey {
        pub fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
            let signature = to_buffer(message)
                .and_then(|data| CryptographicEngine::SignAsync(&self.key, &data)?.join())
                .and_then(|signature| from_buffer(&signature))
                .map_err(error)?;
            if self.is_rsa {
                return Ok(signature);
            }
            // Windows gives both numbers one after the other; signatures carry them in DER
            let unreadable = |_| bad("the certificate could not sign");
            match signature.len() {
                64 => p256::ecdsa::Signature::from_slice(&signature)
                    .map(|s| s.to_der().as_bytes().to_vec())
                    .map_err(unreadable),
                96 => p384::ecdsa::Signature::from_slice(&signature)
                    .map(|s| s.to_der().as_bytes().to_vec())
                    .map_err(unreadable),
                _ => Err(bad(
                    "the certificate uses a kind of key that is not supported",
                )),
            }
        }
    }

    pub fn open(id: &str) -> Result<Signer> {
        apart(|| {
            let (win, cert, _) = installed()?
                .into_iter()
                .find(|(_, _, own)| own == id)
                .ok_or_else(|| bad("the certificate is no longer installed"))?;
            let key_info = &cert.tbs_certificate().subject_public_key_info().algorithm;
            let is_rsa = key_info.oid == oid(OID_RSA);
            let padding = if is_rsa {
                CryptographicPadding::RsaPkcs1V15
            } else {
                CryptographicPadding::None
            };
            let key = HashAlgorithmNames::Sha256()
                .and_then(|hash| {
                    PersistedKeyProvider::OpenKeyPairFromCertificateAsync(&win, &hash, padding)?
                        .join()
                })
                .map_err(error)?;
            let chain = chain_of(&win).map(|(chain, _)| chain).unwrap_or_default();
            Ok(Signer {
                cert,
                chain,
                key: Key::Installed(InstalledKey { key, is_rsa }),
            })
        })
    }

    /// Intermediate certificates and what Windows thinks of the chain, without going online.
    fn chain_of(
        cert: &WinCertificate,
    ) -> windows::core::Result<(Vec<Certificate>, ChainValidationResult)> {
        build_chain(cert, Vec::new())
    }

    fn build_chain(
        cert: &WinCertificate,
        extra: Vec<Option<WinCertificate>>,
    ) -> windows::core::Result<(Vec<Certificate>, ChainValidationResult)> {
        let options = ChainBuildingParameters::new()?;
        options.SetNetworkRetrievalEnabled(false)?;
        options.SetRevocationCheckEnabled(false)?;
        options.SetCurrentTimeValidationEnabled(false)?;
        let extra: windows_collections::IIterable<WinCertificate> = extra.into();
        let chain = cert
            .BuildChainWithParametersAsync(&extra, &options)?
            .join()?;
        let mut others = Vec::new();
        for link in chain.GetCertificates(false)? {
            let der = from_buffer(&link.GetCertificateBlob()?)?;
            if let Ok(link) = Certificate::from_der(&der) {
                others.push(link);
            }
        }
        // The first is the certificate itself
        let others = others.into_iter().skip(1).collect();
        Ok((others, chain.Validate()?))
    }

    /// Whether Windows trusts the issuer of `cert`.
    pub fn trust(cert: &Certificate, others: &[Certificate]) -> Option<SignerTrust> {
        let load = |cert: &Certificate| {
            let der = cert.to_der().ok()?;
            WinCertificate::CreateCertificate(&to_buffer(&der).ok()?).ok()
        };
        apart(|| {
            let result = load(cert).and_then(|own| {
                let extra = others.iter().filter_map(load).map(Some).collect();
                build_chain(&own, extra).ok()
            });
            Ok(result.map(|(_, result)| match result {
                ChainValidationResult::Success => SignerTrust::Trusted,
                ChainValidationResult::Revoked => SignerTrust::Revoked,
                ChainValidationResult::Expired => SignerTrust::Expired,
                _ => SignerTrust::Unknown,
            }))
        })
        .ok()
        .flatten()
    }
}

/// Certificates installed in Windows that can sign, valid ones first.
pub fn list_signing_certificates() -> Result<Vec<SigningCertificate>> {
    #[cfg(windows)]
    return store::list();
    #[cfg(not(windows))]
    Ok(Vec::new())
}

/// Check a certificate file and its password before signing with it.
pub fn read_certificate_file(path: &Path, password: &str) -> Result<SigningCertificate> {
    Ok(describe(
        &Signer::from_file(path, password)?.cert,
        String::new(),
    ))
}

// ---------------------------------------------------------------------------
// Signing
// ---------------------------------------------------------------------------

#[derive(Sequence)]
struct EssCertIdV2 {
    /// The hash algorithm is left out because SHA-256 is the default
    cert_hash: OctetString,
}

#[derive(Sequence)]
struct SigningCertificateV2 {
    certs: Vec<EssCertIdV2>,
}

fn attribute(kind: &'static str, value: &impl Encode) -> der::Result<Attribute> {
    let value = Any::from_der(&value.to_der()?)?;
    Ok(Attribute {
        oid: oid(kind),
        values: SetOfVec::try_from(vec![value])?,
    })
}

/// Detached CMS signature of the content with this SHA-256 digest.
fn signed_message(signer: &Signer, digest: &[u8]) -> Result<Vec<u8>> {
    let sha256 = AlgorithmIdentifierOwned {
        oid: oid(OID_SHA256),
        parameters: None,
    };
    let cert_hash = sha2::Sha256::digest(signer.cert.to_der().map_err(der_error)?);
    let build = || -> der::Result<SignedAttributes> {
        let own = SigningCertificateV2 {
            certs: vec![EssCertIdV2 {
                cert_hash: OctetString::new(cert_hash.to_vec())?,
            }],
        };
        SignedAttributes::try_from(vec![
            attribute(OID_CONTENT_TYPE, &oid(OID_DATA))?,
            attribute(OID_MESSAGE_DIGEST, &OctetString::new(digest.to_vec())?)?,
            attribute(OID_SIGNING_CERT_V2, &own)?,
        ])
    };
    let signed_attrs = build().map_err(der_error)?;
    let signature = signer
        .key
        .sign(&signed_attrs.to_der().map_err(der_error)?)?;

    let build = || -> der::Result<Vec<u8>> {
        let tbs = signer.cert.tbs_certificate();
        let info = SignerInfo {
            version: CmsVersion::V1,
            sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
                issuer: tbs.issuer().clone(),
                serial_number: tbs.serial_number().clone(),
            }),
            digest_alg: sha256.clone(),
            signed_attrs: Some(signed_attrs),
            signature_algorithm: signer.key.algorithm(),
            signature: OctetString::new(signature)?,
            unsigned_attrs: None,
        };
        let mut certs = SetOfVec::new();
        for cert in std::iter::once(&signer.cert).chain(&signer.chain) {
            // The same certificate may be twice in the file
            let _ = certs.insert(CertificateChoices::Certificate(cert.clone()));
        }
        let data = SignedData {
            version: CmsVersion::V1,
            digest_algorithms: SetOfVec::try_from(vec![sha256])?,
            encap_content_info: EncapsulatedContentInfo {
                econtent_type: oid(OID_DATA),
                econtent: None,
            },
            certificates: Some(CertificateSet(certs)),
            crls: None,
            signer_infos: SignerInfos(SetOfVec::try_from(vec![info])?),
        };
        ContentInfo {
            content_type: oid(OID_SIGNED_DATA),
            content: Any::encode_from(&data)?,
        }
        .to_der()
    };
    build().map_err(der_error)
}

fn root_and_catalog(doc: &Document) -> Result<(ObjectId, Dictionary)> {
    let root = doc.trailer.get(b"Root")?.as_reference()?;
    Ok((root, doc.get_dictionary(root)?.clone()))
}

fn owned_dict(doc: &Document, value: Option<&Object>) -> Dictionary {
    value
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default()
}

/// Sign a PDF with a certificate and return the name of its owner. The document must be ready:
/// any later change breaks the signature.
pub fn sign_pdf(
    input: &Path,
    source: &CertificateSource,
    options: &SignatureOptions,
    output: &Path,
) -> Result<String> {
    let bytes = std::fs::read(input)?;
    let prev = Document::load_mem(&bytes)?;
    if prev.is_encrypted() || prev.encryption_state.is_some() {
        return Err(bad("remove the password of the document before signing it"));
    }
    let signer = Signer::open(source)?;
    let (from, until) = valid_range(&signer.cert);
    if !(from..=until).contains(&unix_now()) {
        return Err(bad("the certificate has expired or is not valid yet"));
    }
    let name = display_name(signer.cert.tbs_certificate().subject());

    let pages = prev.get_pages();
    let page = options.page.unwrap_or(1);
    let page_id = *pages.get(&page).ok_or(PdfError::PageOutOfRange {
        page,
        total: pages.len() as u32,
    })?;
    let (root_id, mut catalog) = root_and_catalog(&prev)?;
    let mut form = owned_dict(&prev, catalog.get(b"AcroForm").ok());
    let mut fields = form
        .get(b"Fields")
        .ok()
        .and_then(|o| resolve_obj(&prev, o)?.as_array().ok())
        .cloned()
        .unwrap_or_default();
    let taken: Vec<String> = signature_fields(&prev)
        .into_iter()
        .map(|f| f.name)
        .collect();
    let field_name = (1..)
        .map(|n| format!("Firma{n}"))
        .find(|n| !taken.contains(n))
        .unwrap_or_default();

    // Room for the signature, which is only known once everything else is written
    let certs_len: usize = std::iter::once(&signer.cert)
        .chain(&signer.chain)
        .map(|c| c.to_der().map_or(4096, |d| d.len()))
        .sum();
    let room = certs_len + 4096;

    let mut annots = annots_of(&prev, page_id);
    let mut page_dict = prev.get_dictionary(page_id)?.clone();
    let mut doc = IncrementalDocument::create_from(bytes, prev);
    let mut signature = dictionary! {
        "Type" => "Sig",
        "Filter" => "Adobe.PPKLite",
        "SubFilter" => "ETSI.CAdES.detached",
        "ByteRange" => vec![0.into(), RANGE_ROOM.into(), RANGE_ROOM.into(), RANGE_ROOM.into()],
        "Contents" => Object::String(vec![0; room], StringFormat::Hexadecimal),
        "M" => pdf_date_now(),
        "Name" => lopdf::text_string(&name),
    };
    for (key, value) in [("Reason", &options.reason), ("Location", &options.location)] {
        if !value.trim().is_empty() {
            signature.set(key, lopdf::text_string(value.trim()));
        }
    }
    let signature_id = doc.new_document.add_object(signature);
    let mut widget = dictionary! {
        "Type" => "Annot",
        "Subtype" => "Widget",
        "FT" => "Sig",
        "T" => lopdf::text_string(&field_name),
        "V" => signature_id,
        // Print and locked
        "F" => 4 | 128,
        "P" => page_id,
        "Rect" => vec![0.into(), 0.into(), 0.into(), 0.into()],
    };
    if let Some(rect) = options.rect {
        let (area, appearance) = appearance(&mut doc, page_id, rect, &name, options)?;
        widget.set("Rect", area);
        widget.set("AP", dictionary! { "N" => appearance });
    }
    let widget_id = doc.new_document.add_object(widget);
    annots.push(widget_id.into());
    page_dict.set("Annots", annots);
    doc.new_document.set_object(page_id, page_dict);
    fields.push(widget_id.into());
    form.set("Fields", fields);
    // The document has signatures and must only grow
    form.set("SigFlags", 3);
    let form_id = doc.new_document.add_object(form);
    catalog.set("AcroForm", form_id);
    doc.new_document.set_object(root_id, catalog);

    let start = doc.get_prev_documents_bytes().len();
    let mut file = Vec::new();
    doc.save_to(&mut file)?;
    let contents = fill_byte_range(&mut file, start, room)?;
    let mut hasher = sha2::Sha256::new();
    hasher.update(&file[..contents.start]);
    hasher.update(&file[contents.end..]);
    let message = signed_message(&signer, &hasher.finalize())?;
    if message.len() > room {
        return Err(bad("the certificate chain is too long"));
    }
    for (i, byte) in message.iter().enumerate() {
        let at = contents.start + 1 + i * 2;
        file[at..at + 2].copy_from_slice(format!("{byte:02x}").as_bytes());
    }

    // Never hand over a signed file that others would reject
    let check = Document::load_mem(&file)?;
    let ours = read_signatures(&check, &file)
        .into_iter()
        .find(|s| s.field == field_name);
    if check.get_pages().len() != pages.len()
        || !ours.is_some_and(|s| s.status == SignatureStatus::Valid && s.covers_document)
    {
        return Err(bad(
            "the signed file could not be verified, so it was not saved",
        ));
    }
    crate::write_atomic(output, |f| Ok(std::io::Write::write_all(f, &file)?))?;
    Ok(name)
}

/// Placeholder as wide as the largest offset of a PDF.
const RANGE_ROOM: i64 = 9_999_999_999;

/// Write the real `/ByteRange` over its placeholder and return where `/Contents` is, with its
/// angle brackets.
fn fill_byte_range(file: &mut [u8], start: usize, room: usize) -> Result<Range<usize>> {
    let lost = || bad("the signature could not be written");
    let find = |file: &[u8], from: usize, what: &[u8]| {
        file[from..]
            .windows(what.len())
            .position(|w| w == what)
            .map(|at| from + at)
    };
    // The placeholder is unlike anything else, so it cannot be confused with other content
    let zeros = vec![b'0'; room * 2];
    let open = find(file, start, &zeros).ok_or_else(lost)? - 1;
    let contents = open..open + room * 2 + 2;
    if file[open] != b'<' || file.get(contents.end - 1) != Some(&b'>') {
        return Err(lost());
    }
    let mark = RANGE_ROOM.to_string();
    let first = find(file, start, mark.as_bytes()).ok_or_else(lost)?;
    let from = file[..first]
        .iter()
        .rposition(|b| *b == b'[')
        .ok_or_else(lost)?;
    let to = find(file, first, b"]").ok_or_else(lost)?;
    let range = format!(
        "0 {} {} {}",
        contents.start,
        contents.end,
        file.len() - contents.end
    );
    let slot = &mut file[from + 1..to];
    if range.len() > slot.len() {
        return Err(lost());
    }
    slot.fill(b' ');
    slot[..range.len()].copy_from_slice(range.as_bytes());
    Ok(contents)
}

/// Drawing of the visible signature: the text, and the image at its left when there is one.
fn appearance(
    doc: &mut IncrementalDocument,
    page_id: ObjectId,
    rect: NormalizedRect,
    name: &str,
    options: &SignatureOptions,
) -> Result<(Vec<Object>, ObjectId)> {
    let prev = doc.get_prev_documents();
    let (page_w, page_h) = displayed_size(prev, page_id);
    let to_user = displayed_to_user(prev, page_id);
    let w = rect.width.clamp(0.02, 1.0) * page_w;
    let h = rect.height.clamp(0.01, 1.0) * page_h;
    let x = rect.x.clamp(0.0, 1.0) * page_w;
    let y = (page_h - rect.y.clamp(0.0, 1.0) * page_h - h).max(0.0);

    let (y4, mo, d, ..) = utc_now();
    let default = [
        "Firmado digitalmente por".to_string(),
        "{name}".to_string(),
        format!("{d:02}/{mo:02}/{y4}"),
    ];
    let lines = if options.lines.is_empty() {
        &default[..]
    } else {
        &options.lines[..]
    };
    let new = &mut doc.new_document;
    let mut fonts = Dictionary::new();
    for (key, base) in [("F", "Helvetica"), ("B", "Helvetica-Bold")] {
        let font = new.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base,
            "Encoding" => "WinAnsiEncoding",
        });
        fonts.set(key, font);
    }
    let mut resources = dictionary! { "Font" => fonts };
    let mut content = String::from("q 0.98 0.98 1 rg 0.45 0.5 0.65 RG 0.6 w ");
    content.push_str(&format!("0.3 0.3 {} {} re B Q\n", w - 0.6, h - 0.6));
    let pad = (h * 0.08).clamp(1.5, 6.0);
    let mut text_x = pad;
    if let Some(png) = &options.image_png {
        let (image, iw, ih) = add_png_image(new, png)?;
        resources.set("XObject", dictionary! { "I" => image });
        let room_w = w * 0.4 - pad;
        let room_h = h - pad * 2.0;
        let scale = (room_w / iw as f32).min(room_h / ih as f32);
        let (dw, dh) = (iw as f32 * scale, ih as f32 * scale);
        let (dx, dy) = (pad + (room_w - dw) / 2.0, (h - dh) / 2.0);
        content.push_str(&format!("q {dw} 0 0 {dh} {dx} {dy} cm /I Do Q\n"));
        text_x = w * 0.4 + pad;
    }
    let texts: Vec<(String, bool)> = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| (l.replace("{name}", name), l.contains("{name}")))
        .collect();
    let width_of = |text: &str, bold: bool| -> f32 {
        let font = if bold { "Helvetica-Bold" } else { "Helvetica" };
        text.chars()
            .map(|c| standard_width(font, c).unwrap_or(600.0))
            .sum::<f32>()
            / 1000.0
    };
    let widest = texts
        .iter()
        .map(|(t, b)| width_of(t, *b))
        .fold(0.1, f32::max);
    let size = ((h - pad * 2.0) / (texts.len().max(1) as f32 * 1.2))
        .min((w - text_x - pad).max(1.0) / widest)
        .clamp(1.0, 14.0);
    let block = texts.len() as f32 * size * 1.2;
    let mut line_y = (h + block) / 2.0 - size * 0.95;
    let mut stream = content.into_bytes();
    stream.extend_from_slice(b"BT 0.1 0.12 0.2 rg\n");
    for (text, bold) in &texts {
        let font = if *bold { "B" } else { "F" };
        stream.extend_from_slice(
            format!("/{font} {size} Tf 1 0 0 1 {text_x} {line_y} Tm (").as_bytes(),
        );
        for byte in crate::page::encode_winansi_bytes(text) {
            if matches!(byte, b'(' | b')' | b'\\') {
                stream.push(b'\\');
            }
            stream.push(byte);
        }
        stream.extend_from_slice(b") Tj\n");
        line_y -= size * 1.2;
    }
    stream.extend_from_slice(b"ET");

    let numbers = |v: &[f32]| v.iter().map(|n| (*n).into()).collect::<Vec<Object>>();
    let [a, b, c, d, ..] = to_user;
    let form = new.add_object(lopdf::Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => numbers(&[0.0, 0.0, w, h]),
            "Matrix" => numbers(&[a, b, c, d, 0.0, 0.0]),
            "Resources" => resources,
        },
        stream,
    ));
    let area = transformed_bbox(to_user, [x, y, x + w, y + h]);
    Ok((numbers(&area), form))
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

struct SignatureField {
    name: String,
    page_number: Option<u32>,
    value: Dictionary,
}

fn text_of(doc: &Document, dict: &Dictionary, key: &[u8]) -> String {
    match dict.get(key).ok().and_then(|o| resolve_obj(doc, o)) {
        Some(Object::String(bytes, _)) => decode_pdf_string(bytes),
        _ => String::new(),
    }
}

/// Signature fields that are already signed.
fn signature_fields(doc: &Document) -> Vec<SignatureField> {
    let Ok((_, catalog)) = root_and_catalog(doc) else {
        return Vec::new();
    };
    let mut on_page = std::collections::HashMap::new();
    for (number, page_id) in doc.get_pages() {
        for annot in annots_of(doc, page_id) {
            if let Ok(id) = annot.as_reference() {
                on_page.insert(id, number);
            }
        }
    }
    let form = owned_dict(doc, catalog.get(b"AcroForm").ok());
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let list = |dict: &Dictionary, key: &[u8]| -> Vec<Object> {
        dict.get(key)
            .ok()
            .and_then(|o| resolve_obj(doc, o)?.as_array().ok())
            .cloned()
            .unwrap_or_default()
    };
    let mut pending: Vec<(Object, String, bool)> = list(&form, b"Fields")
        .into_iter()
        .rev()
        .map(|f| (f, String::new(), false))
        .collect();
    while let Some((object, parent, parent_is_sig)) = pending.pop() {
        let id = object.as_reference().ok();
        if id.is_some_and(|id| !seen.insert(id)) {
            continue;
        }
        let Some(Ok(field)) = resolve_obj(doc, &object).map(Object::as_dict) else {
            continue;
        };
        let own = text_of(doc, field, b"T");
        let name = match (parent.is_empty(), own.is_empty()) {
            (_, true) => parent,
            (true, false) => own,
            (false, false) => format!("{parent}.{own}"),
        };
        let is_sig = match field.get(b"FT").and_then(Object::as_name) {
            Ok(kind) => kind == b"Sig",
            Err(_) => parent_is_sig,
        };
        let kids = list(field, b"Kids");
        if is_sig && field.has(b"V") {
            let page_of = |o: &Object| on_page.get(&o.as_reference().ok()?).copied();
            found.push(SignatureField {
                name,
                page_number: page_of(&object).or_else(|| kids.iter().find_map(page_of)),
                value: owned_dict(doc, field.get(b"V").ok()),
            });
            continue;
        }
        pending.extend(kids.into_iter().rev().map(|k| (k, name.clone(), is_sig)));
    }
    found
}

/// Signatures of a document, in the order they were made, and whether they still hold.
pub fn list_signatures(path: &Path) -> Result<Vec<SignatureInfo>> {
    let bytes = std::fs::read(path)?;
    let doc = Document::load_mem(&bytes)?;
    Ok(read_signatures(&doc, &bytes))
}

fn read_signatures(doc: &Document, file: &[u8]) -> Vec<SignatureInfo> {
    let mut found: Vec<(usize, SignatureInfo)> = signature_fields(doc)
        .into_iter()
        .map(|field| {
            let range = byte_range(doc, &field.value);
            let end = range.map_or(usize::MAX, |r| r[2].saturating_add(r[3]));
            let read = range
                .filter(|range| is_sound(*range, file))
                .map(|range| check(doc, &field.value, range, file));
            let (status, trust, signer, issuer, signed_at) = match read {
                Some(Ok(c)) => (c.status, c.trust, c.signer, c.issuer, c.signed_at),
                Some(Err(())) => (
                    SignatureStatus::Unsupported,
                    SignerTrust::Unknown,
                    String::new(),
                    String::new(),
                    None,
                ),
                None => (
                    SignatureStatus::Broken,
                    SignerTrust::Unknown,
                    String::new(),
                    String::new(),
                    None,
                ),
            };
            let text = |key: &[u8]| text_of(doc, &field.value, key);
            let info = SignatureInfo {
                field: field.name,
                page_number: field.page_number,
                signer: if signer.is_empty() {
                    text(b"Name")
                } else {
                    signer
                },
                issuer,
                date: crate::annots::iso_date(&text(b"M")).or(signed_at),
                reason: text(b"Reason"),
                location: text(b"Location"),
                status,
                trust,
                // Some programs leave line ends after the signed part
                covers_document: file
                    .get(end..)
                    .is_some_and(|rest| rest.iter().all(u8::is_ascii_whitespace)),
            };
            (end, info)
        })
        .collect();
    found.sort_by_key(|(end, _)| *end);
    found.into_iter().map(|(_, info)| info).collect()
}

fn byte_range(doc: &Document, value: &Dictionary) -> Option<[usize; 4]> {
    let range = resolve_obj(doc, value.get(b"ByteRange").ok()?)?
        .as_array()
        .ok()?;
    let numbers: Vec<usize> = range
        .iter()
        .filter_map(|o| usize::try_from(resolve_obj(doc, o)?.as_i64().ok()?).ok())
        .collect();
    numbers.try_into().ok()
}

/// Whether the signature covers everything up to its end except its own value. Otherwise content
/// could be hidden in the part that is not signed.
fn is_sound([start, len, next, rest]: [usize; 4], file: &[u8]) -> bool {
    let end = next.checked_add(rest);
    start == 0
        && len < next
        && end.is_some_and(|end| end <= file.len())
        && file[len] == b'<'
        && file[next - 1] == b'>'
        && file[len + 1..next - 1]
            .iter()
            .all(|b| b.is_ascii_hexdigit() || b.is_ascii_whitespace())
}

struct Checked {
    status: SignatureStatus,
    trust: SignerTrust,
    signer: String,
    issuer: String,
    signed_at: Option<String>,
}

fn hash_with(algorithm: ObjectIdentifier, parts: &[&[u8]]) -> Option<Vec<u8>> {
    fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
        let mut hasher = D::new();
        parts.iter().for_each(|p| hasher.update(p));
        hasher.finalize().to_vec()
    }
    Some(match algorithm.to_string().as_str() {
        OID_SHA1 => run::<sha1::Sha1>(parts),
        OID_SHA256 => run::<sha2::Sha256>(parts),
        OID_SHA384 => run::<sha2::Sha384>(parts),
        OID_SHA512 => run::<sha2::Sha512>(parts),
        _ => return None,
    })
}

/// The signature without the zeros that fill its space.
fn trimmed(der: &[u8]) -> &[u8] {
    let len = match der {
        [_, len @ 0..=0x7f, ..] => 2 + *len as usize,
        [_, first @ 0x81..=0x84, rest @ ..] => {
            let count = (*first & 0x7f) as usize;
            let value = rest
                .iter()
                .take(count)
                .fold(0usize, |n, b| (n << 8) | *b as usize);
            value.saturating_add(2 + count)
        }
        // Indefinite length: ends with two zeros per level still open
        _ => {
            let used = der.iter().rposition(|b| *b != 0).map_or(0, |at| at + 1);
            return der.get(..used + 8).unwrap_or(der);
        }
    };
    der.get(..len).unwrap_or(der)
}

fn parse_message(bytes: &[u8]) -> Option<SignedData> {
    let info = match ContentInfo::from_der(trimmed(bytes)) {
        Ok(info) => info,
        Err(_) => {
            // Older programs use BER, whose end cannot be known beforehand
            let bytes = trimmed(bytes);
            (0..=8.min(bytes.len()))
                .find_map(|cut| ContentInfo::from_ber(&bytes[..bytes.len() - cut]).ok())?
        }
    };
    if info.content_type != oid(OID_SIGNED_DATA) {
        return None;
    }
    let content = info.content.to_der().ok()?;
    SignedData::from_der(&content)
        .or_else(|_| SignedData::from_ber(&content))
        .ok()
}

fn is_signer(cert: &Certificate, sid: &SignerIdentifier) -> bool {
    let tbs = cert.tbs_certificate();
    match sid {
        SignerIdentifier::IssuerAndSerialNumber(id) => {
            *tbs.serial_number() == id.serial_number && *tbs.issuer() == id.issuer
        }
        SignerIdentifier::SubjectKeyIdentifier(id) => {
            matches!(tbs.get_extension::<SubjectKeyIdentifier>(), Ok(Some((_, own))) if own == *id)
        }
    }
}

/// `Err` when the signature is of a kind that cannot be checked.
fn check(
    doc: &Document,
    value: &Dictionary,
    range: [usize; 4],
    file: &[u8],
) -> std::result::Result<Checked, ()> {
    let filter = value
        .get(b"SubFilter")
        .and_then(Object::as_name)
        .unwrap_or_default();
    let contents = match value
        .get(b"Contents")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
    {
        Some(Object::String(bytes, _)) => bytes,
        _ => return Err(()),
    };
    // What is checked must be what is in the file at the place left out of the signature
    let digit = |b: &u8| (*b as char).to_digit(16).map(|d| d as u8);
    let written: Vec<u8> = file[range[1] + 1..range[2] - 1]
        .iter()
        .filter_map(digit)
        .collect();
    let written = written.as_chunks::<2>().0.iter().map(|[a, b]| a << 4 | b);
    let same = written.eq(contents.iter().copied());

    let data = parse_message(contents).ok_or(())?;
    let info = data.signer_infos.0.get(0).ok_or(())?;
    let certs: Vec<Certificate> = data
        .certificates
        .iter()
        .flat_map(|set| set.0.iter())
        .filter_map(|c| match c {
            CertificateChoices::Certificate(cert) => Some(cert.clone()),
            _ => None,
        })
        .collect();
    let cert = certs.iter().find(|c| is_signer(c, &info.sid)).ok_or(())?;

    let signed = [&file[..range[1]], &file[range[2]..range[2] + range[3]]];
    let digest_oid = info.digest_alg.oid;
    let content_ok;
    let digest = if filter == b"adbe.pkcs7.sha1" {
        // The signed content is itself the SHA-1 digest of the file
        let inner = data.encap_content_info.econtent.as_ref().ok_or(())?;
        content_ok = hash_with(oid(OID_SHA1), &signed).as_deref() == Some(inner.value());
        hash_with(digest_oid, &[inner.value()]).ok_or(())?
    } else {
        content_ok = true;
        hash_with(digest_oid, &signed).ok_or(())?
    };
    let attribute = |wanted: &'static str| {
        info.signed_attrs
            .as_ref()?
            .iter()
            .find(|a| a.oid == oid(wanted))?
            .values
            .get(0)
    };
    let signature = info.signature.as_bytes();
    let signature_ok = match &info.signed_attrs {
        Some(attrs) => {
            let claimed = attribute(OID_MESSAGE_DIGEST)
                .and_then(|v| v.decode_as::<OctetString>().ok())
                .is_some_and(|v| v.as_bytes() == digest);
            let message = attrs.to_der().map_err(|_| ())?;
            claimed
                && verify_with(
                    cert,
                    &info.signature_algorithm,
                    digest_oid,
                    &message,
                    signature,
                )
                .ok_or(())?
        }
        None => verify_hash(
            cert,
            &info.signature_algorithm,
            digest_oid,
            &digest,
            signature,
        )
        .ok_or(())?,
    };

    let signing_time =
        attribute(OID_SIGNING_TIME).and_then(|v| v.decode_as::<x509_cert::time::Time>().ok());
    let claimed_time = signing_time
        .map(|t| t.to_unix_duration().as_secs())
        .or_else(|| unix_from_pdf_date(&text_of(doc, value, b"M")))
        .unwrap_or_else(unix_now);
    let (from, until) = valid_range(cert);
    let tbs = cert.tbs_certificate();
    let trust = if !(from..=until).contains(&claimed_time) {
        SignerTrust::Expired
    } else if tbs.subject() == tbs.issuer() {
        match windows_trust(cert, &certs) {
            Some(SignerTrust::Trusted) => SignerTrust::Trusted,
            _ => SignerTrust::SelfSigned,
        }
    } else {
        windows_trust(cert, &certs).unwrap_or(SignerTrust::Unknown)
    };
    Ok(Checked {
        status: if same && content_ok && signature_ok {
            SignatureStatus::Valid
        } else {
            SignatureStatus::Broken
        },
        trust,
        signer: display_name(tbs.subject()),
        issuer: display_name(tbs.issuer()),
        signed_at: signing_time.map(|t| t.to_date_time().to_string()),
    })
}

#[cfg(windows)]
fn windows_trust(cert: &Certificate, others: &[Certificate]) -> Option<SignerTrust> {
    store::trust(cert, others)
}

#[cfg(not(windows))]
fn windows_trust(_: &Certificate, _: &[Certificate]) -> Option<SignerTrust> {
    None
}

fn unix_from_pdf_date(raw: &str) -> Option<u64> {
    let iso = crate::annots::iso_date(raw)?;
    let date: der::DateTime = format!("{}Z", &iso[..19]).parse().ok()?;
    let zone = &iso[19..];
    let part = |r: Range<usize>| zone.get(r).and_then(|t| t.parse::<u64>().ok()).unwrap_or(0);
    let shift = part(1..3) * 3600 + part(4..6) * 60;
    let local = date.unix_duration().as_secs();
    Some(if zone.starts_with('-') {
        local + shift
    } else {
        local.saturating_sub(shift)
    })
}

fn verify_with(
    cert: &Certificate,
    algorithm: &AlgorithmIdentifierOwned,
    digest: ObjectIdentifier,
    message: &[u8],
    signature: &[u8],
) -> Option<bool> {
    let digest = signature_digest(algorithm, digest);
    verify_hash(
        cert,
        algorithm,
        digest,
        &hash_with(digest, &[message])?,
        signature,
    )
}

/// Some algorithms carry their own digest, such as "RSA with SHA-256".
fn signature_digest(
    algorithm: &AlgorithmIdentifierOwned,
    digest: ObjectIdentifier,
) -> ObjectIdentifier {
    match algorithm.oid.to_string().as_str() {
        "1.2.840.113549.1.1.5" | "1.2.840.10045.4.1" => oid(OID_SHA1),
        "1.2.840.113549.1.1.11" | OID_ECDSA_SHA256 => oid(OID_SHA256),
        "1.2.840.113549.1.1.12" | "1.2.840.10045.4.3.3" => oid(OID_SHA384),
        "1.2.840.113549.1.1.13" | "1.2.840.10045.4.3.4" => oid(OID_SHA512),
        _ => digest,
    }
}

/// Check the signature of a digest. `None` when the algorithm is not supported.
fn verify_hash(
    cert: &Certificate,
    algorithm: &AlgorithmIdentifierOwned,
    digest: ObjectIdentifier,
    hash: &[u8],
    signature: &[u8],
) -> Option<bool> {
    use p256::ecdsa::signature::hazmat::PrehashVerifier;
    use pkcs8::DecodePublicKey;
    let digest = digest.to_string();
    let info = cert.tbs_certificate().subject_public_key_info();
    let spki = info.to_der().ok()?;
    match info.algorithm.oid.to_string().as_str() {
        OID_RSA => {
            let key = rsa::PublicKey::from_public_key_der(&spki).ok()?;
            if algorithm.oid == oid(OID_RSA_PSS) {
                return Some(
                    match digest.as_str() {
                        OID_SHA256 => key.verify(rsa::Pss::<sha2::Sha256>::new(), hash, signature),
                        OID_SHA384 => key.verify(rsa::Pss::<sha2::Sha384>::new(), hash, signature),
                        OID_SHA512 => key.verify(rsa::Pss::<sha2::Sha512>::new(), hash, signature),
                        _ => return None,
                    }
                    .is_ok(),
                );
            }
            let scheme = match digest.as_str() {
                OID_SHA1 => rsa::Pkcs1v15Sign::new::<sha1::Sha1>(),
                OID_SHA256 => rsa::Pkcs1v15Sign::new::<sha2::Sha256>(),
                OID_SHA384 => rsa::Pkcs1v15Sign::new::<sha2::Sha384>(),
                OID_SHA512 => rsa::Pkcs1v15Sign::new::<sha2::Sha512>(),
                _ => return None,
            };
            Some(key.verify(scheme, hash, signature).is_ok())
        }
        OID_EC => {
            let curve = info.algorithm.parameters.as_ref()?;
            let curve = curve.decode_as::<ObjectIdentifier>().ok()?.to_string();
            match curve.as_str() {
                OID_P256 => {
                    let key = p256::ecdsa::VerifyingKey::from_public_key_der(&spki).ok()?;
                    let signature = p256::ecdsa::Signature::from_der(signature);
                    Some(signature.is_ok_and(|s| key.verify_prehash(hash, &s).is_ok()))
                }
                OID_P384 => {
                    let key = p384::ecdsa::VerifyingKey::from_public_key_der(&spki).ok()?;
                    let signature = p384::ecdsa::Signature::from_der(signature);
                    Some(signature.is_ok_and(|s| key.verify_prehash(hash, &s).is_ok()))
                }
                _ => None,
            }
        }
        _ => None,
    }
}
