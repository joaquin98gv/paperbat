//! Digital signatures. The certificates are made here and are worth nothing outside the tests.

use der::{Decode, Encode};
use p12_keystore::{KeyStore, KeyStoreEntry, PrivateKey, PrivateKeyChain};
use pdf_core::*;
use pkcs8::EncodePrivateKey;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;
use x509_cert::Certificate;
use x509_cert::builder::{Builder, CertificateBuilder, profile::cabf::Root};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{EncodePublicKey, SubjectPublicKeyInfo};
use x509_cert::time::Validity;

const PASSWORD: &str = "clave-ñ-123";

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quinti_digital_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_pfx(path: &Path, key: &[u8], cert: &Certificate) {
    let cert = p12_keystore::Certificate::from_der(&cert.to_der().unwrap()).unwrap();
    let chain = PrivateKeyChain::new("1", PrivateKey::from_der(key).unwrap(), [cert]);
    let mut store = KeyStore::new();
    store.add_entry("firma", KeyStoreEntry::PrivateKeyChain(chain));
    let bytes = store
        .writer(PASSWORD)
        .encryption_iterations(100)
        .mac_iterations(100)
        .write()
        .unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn builder(name: &str, public_key: &[u8]) -> CertificateBuilder<Root> {
    let profile = Root::new(
        false,
        Name::from_str(&format!("CN={name},O=Pruebas,C=BO")).unwrap(),
    )
    .unwrap();
    CertificateBuilder::new(
        profile,
        SerialNumber::from(42u32),
        Validity::from_now(Duration::from_secs(3600)).unwrap(),
        SubjectPublicKeyInfo::from_der(public_key).unwrap(),
    )
    .unwrap()
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).unwrap();
    bytes
}

fn ec_certificate(path: &Path, name: &str) -> CertificateSource {
    let key = p256::ecdsa::SigningKey::from_slice(&random::<32>()).unwrap();
    let public = key.verifying_key().to_public_key_der().unwrap();
    let cert = builder(name, public.as_bytes())
        .build::<_, p256::ecdsa::DerSignature>(&key)
        .unwrap();
    write_pfx(path, key.to_pkcs8_der().unwrap().as_bytes(), &cert);
    source(path)
}

fn source(path: &Path) -> CertificateSource {
    CertificateSource::File {
        path: path.to_path_buf(),
        password: PASSWORD.to_string(),
    }
}

fn visible(page: u32) -> SignatureOptions {
    SignatureOptions {
        reason: "Conformidad".into(),
        location: "Santa Cruz".into(),
        page: Some(page),
        rect: Some(NormalizedRect {
            x: 0.5,
            y: 0.8,
            width: 0.4,
            height: 0.1,
        }),
        ..Default::default()
    }
}

#[test]
fn a_signature_holds_until_the_file_changes() {
    let d = dir("holds");
    let (plain, signed) = (d.join("a.pdf"), d.join("b.pdf"));
    create_sample_pdf(&plain, 2).unwrap();
    assert!(list_signatures(&plain).unwrap().is_empty());
    let ana = ec_certificate(&d.join("ana.pfx"), "Ana Peña");
    let name = sign_pdf(&plain, &ana, &visible(2), &signed).unwrap();
    assert_eq!(name, "Ana Peña");

    let before = std::fs::read(&plain).unwrap();
    let after = std::fs::read(&signed).unwrap();
    assert!(after.starts_with(&before), "the original stays as it was");
    let found = list_signatures(&signed).unwrap();
    assert_eq!(found.len(), 1);
    let s = &found[0];
    assert_eq!(s.status, SignatureStatus::Valid);
    assert_eq!(s.trust, SignerTrust::SelfSigned);
    assert!(s.covers_document);
    assert_eq!((s.signer.as_str(), s.page_number), ("Ana Peña", Some(2)));
    assert_eq!(
        (s.reason.as_str(), s.location.as_str()),
        ("Conformidad", "Santa Cruz")
    );
    assert!(s.date.is_some());
    assert_ne!(
        render_page_png(&plain, 2, 1.0).unwrap().png_bytes,
        render_page_png(&signed, 2, 1.0).unwrap().png_bytes,
        "the signature is visible"
    );

    // A second person signs: the first signature still holds
    let twice = d.join("c.pdf");
    let luis = ec_certificate(&d.join("luis.pfx"), "Luis");
    sign_pdf(&signed, &luis, &SignatureOptions::default(), &twice).unwrap();
    let found = list_signatures(&twice).unwrap();
    let state: Vec<_> = found
        .iter()
        .map(|s| (s.signer.as_str(), s.status, s.covers_document))
        .collect();
    assert_eq!(
        state,
        [
            ("Ana Peña", SignatureStatus::Valid, false),
            ("Luis", SignatureStatus::Valid, true)
        ]
    );

    // One altered byte of the original
    let mut altered = after.clone();
    let at = before.len() / 2;
    altered[at] ^= 1;
    let file = d.join("altered.pdf");
    std::fs::write(&file, altered).unwrap();
    if let Ok(found) = list_signatures(&file) {
        assert!(found.iter().all(|s| s.status != SignatureStatus::Valid));
    }

    // Something added at the end is told apart
    let mut longer = after.clone();
    longer.extend_from_slice(b"% agregado\n");
    std::fs::write(&file, longer).unwrap();
    let s = &list_signatures(&file).unwrap()[0];
    assert_eq!(
        (s.status, s.covers_document),
        (SignatureStatus::Valid, false)
    );

    // Editing rewrites the file, and the signature no longer holds
    add_text_annotation(
        &signed,
        1,
        "X",
        0.1,
        0.1,
        12.0,
        RgbColor {
            r: 0.0,
            g: 0.0,
            b: 0.0,
        },
        &file,
    )
    .unwrap();
    assert_eq!(
        list_signatures(&file).unwrap()[0].status,
        SignatureStatus::Broken
    );
}

#[test]
fn rsa_certificates_sign_too() {
    use rsa::pkcs1v15::SigningKey;
    let d = dir("rsa");
    let key = rsa::PrivateKey::new(&mut rsa::rand_core::UnwrapErr(getrandom::SysRng), 2048);
    let key = SigningKey::<sha2::Sha256>::new(key.unwrap());
    let private: &rsa::PrivateKey = key.as_ref();
    let public = private.to_public_key().to_public_key_der().unwrap();
    let cert = builder("Empresa S.R.L.", public.as_bytes())
        .build::<_, rsa::pkcs1v15::Signature>(&key)
        .unwrap();
    let pfx = d.join("rsa.pfx");
    write_pfx(&pfx, private.to_pkcs8_der().unwrap().as_bytes(), &cert);
    let info = read_certificate_file(&pfx, PASSWORD).unwrap();
    assert_eq!(
        (info.name.as_str(), info.expired),
        ("Empresa S.R.L.", false)
    );
    let (plain, signed) = (d.join("a.pdf"), d.join("b.pdf"));
    create_sample_pdf(&plain, 1).unwrap();
    sign_pdf(&plain, &source(&pfx), &visible(1), &signed).unwrap();
    let s = &list_signatures(&signed).unwrap()[0];
    assert_eq!(
        (s.status, s.covers_document),
        (SignatureStatus::Valid, true)
    );
}

#[test]
fn what_cannot_be_signed_is_explained() {
    let d = dir("errors");
    let file = d.join("a.pdf");
    create_sample_pdf(&file, 1).unwrap();
    let pfx = d.join("ana.pfx");
    let ana = ec_certificate(&pfx, "Ana");
    let wrong = CertificateSource::File {
        path: pfx,
        password: "otra".into(),
    };
    let out = d.join("b.pdf");
    let options = SignatureOptions::default();
    let error = sign_pdf(&file, &wrong, &options, &out).unwrap_err();
    assert!(error.to_string().contains("wrong password"), "{error}");
    let protected = d.join("p.pdf");
    protect_pdf(&file, "x", None, &protected).unwrap();
    assert!(sign_pdf(&protected, &ana, &options, &out).is_err());
    assert!(!out.exists());
}
