use crate::sync::SyncError;
use crate::sync::hlc::new_uuid_v4;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair};

/// Persistent local device cryptographic identity for mTLS 1.3 LAN sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub device_id: String,
    pub device_name: String,
    pub cert_der: Vec<u8>,
    pub key_pkcs8_der: Vec<u8>,
    pub cert_sha256: String,
}

/// Computes lowercase hex SHA-256 fingerprint of a DER-encoded X.509 certificate.
pub fn cert_sha256_hex(cert_der: &[u8]) -> String {
    let hash = digest(&SHA256, cert_der);
    hex::encode(hash.as_ref())
}

/// Generates a new persistent Ed25519 identity and self-signed X.509 v3 certificate.
pub fn generate_device_identity(device_name: &str) -> Result<DeviceIdentity, SyncError> {
    let device_id = new_uuid_v4();
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| SyncError::Tls("failed to generate Ed25519 keypair".into()))?;
    let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| SyncError::Tls("failed to parse generated Ed25519 PKCS#8".into()))?;

    let cert_der = build_self_signed_ed25519_cert(&device_id, &key_pair, &rng)?;
    let cert_sha256 = cert_sha256_hex(&cert_der);

    Ok(DeviceIdentity {
        device_id,
        device_name: sanitize_device_name(device_name),
        cert_der,
        key_pkcs8_der: pkcs8.as_ref().to_vec(),
        cert_sha256,
    })
}

pub fn sanitize_device_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Folio Pulse Device".to_string();
    }
    trimmed.chars().take(48).collect()
}

/// Builds a minimal RFC 5280 / RFC 8410 self-signed X.509 v3 Ed25519 certificate in DER.
fn build_self_signed_ed25519_cert(
    device_id: &str,
    key_pair: &Ed25519KeyPair,
    rng: &SystemRandom,
) -> Result<Vec<u8>, SyncError> {
    let mut serial = [0u8; 16];
    rng.fill(&mut serial)
        .map_err(|_| SyncError::Tls("failed to draw random certificate serial".into()))?;
    serial[0] = (serial[0] & 0x7f) | 0x01; // strictly positive, non-zero

    let ed25519_alg = der_seq(&der_oid(&[0x2b, 0x65, 0x70])); // 1.3.101.112 (no NULL params)
    let cn = format!("foliopulse:{device_id}");
    let name = der_x509_cn(&cn);

    // RFC 5280: UTCTime (tag 0x17) for years 1950..=2049
    let validity = der_seq(&[
        der_tlv(0x17, b"250101000000Z"),
        der_tlv(0x17, b"450101000000Z"),
    ]
    .concat());

    let spki = der_seq(
        &[
            ed25519_alg.clone(),
            der_bit_string(key_pair.public_key().as_ref()),
        ]
        .concat(),
    );

    let extensions = build_x509_extensions();

    let mut tbs_body = Vec::new();
    tbs_body.extend_from_slice(&der_tlv(0xa0, &der_integer(&[0x02]))); // v3
    tbs_body.extend_from_slice(&der_integer(&serial));
    tbs_body.extend_from_slice(&ed25519_alg);
    tbs_body.extend_from_slice(&name); // issuer
    tbs_body.extend_from_slice(&validity);
    tbs_body.extend_from_slice(&name); // subject
    tbs_body.extend_from_slice(&spki);
    tbs_body.extend_from_slice(&der_tlv(0xa3, &extensions));
    let tbs_der = der_seq(&tbs_body);

    let sig = key_pair.sign(&tbs_der);
    let cert_body = [
        tbs_der,
        ed25519_alg,
        der_bit_string(sig.as_ref()),
    ]
    .concat();
    Ok(der_seq(&cert_body))
}

fn build_x509_extensions() -> Vec<u8> {
    // BasicConstraints (2.5.29.19), critical = TRUE, SEQUENCE {} (cA = FALSE)
    let basic_constraints = der_extension(&[0x55, 0x1d, 0x13], true, &der_seq(&[]));

    // KeyUsage (2.5.29.15), critical = TRUE, digitalSignature (bit 0 => 0x80, 7 unused bits)
    let key_usage_val = der_tlv(0x03, &[0x07, 0x80]);
    let key_usage = der_extension(&[0x55, 0x1d, 0x0f], true, &key_usage_val);

    // ExtendedKeyUsage (2.5.29.37): id-kp-serverAuth (1.3.6.1.5.5.7.3.1) + id-kp-clientAuth (.2)
    let eku_seq = der_seq(
        &[
            der_oid(&[0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01]),
            der_oid(&[0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02]),
        ]
        .concat(),
    );
    let eku = der_extension(&[0x55, 0x1d, 0x25], false, &eku_seq);

    der_seq(&[basic_constraints, key_usage, eku].concat())
}

fn der_extension(oid_bytes: &[u8], critical: bool, value_der: &[u8]) -> Vec<u8> {
    let mut body = der_oid(oid_bytes);
    if critical {
        body.extend_from_slice(&[0x01, 0x01, 0xff]); // BOOLEAN TRUE
    }
    body.extend_from_slice(&der_tlv(0x04, value_der)); // OCTET STRING
    der_seq(&body)
}

fn der_x509_cn(cn: &str) -> Vec<u8> {
    let atv = der_seq(&[der_oid(&[0x55, 0x04, 0x03]), der_tlv(0x0c, cn.as_bytes())].concat());
    der_seq(&der_tlv(0x31, &atv))
}

fn der_seq(content: &[u8]) -> Vec<u8> {
    der_tlv(0x30, content)
}

fn der_oid(encoded_oid: &[u8]) -> Vec<u8> {
    der_tlv(0x06, encoded_oid)
}

fn der_integer(unsigned_be: &[u8]) -> Vec<u8> {
    let mut trimmed = unsigned_be;
    while trimmed.len() > 1 && trimmed[0] == 0 {
        trimmed = &trimmed[1..];
    }
    let mut content = Vec::with_capacity(trimmed.len() + 1);
    if trimmed.first().is_some_and(|b| b & 0x80 != 0) {
        content.push(0x00);
    }
    content.extend_from_slice(trimmed);
    der_tlv(0x02, &content)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut content = Vec::with_capacity(bytes.len() + 1);
    content.push(0x00); // 0 unused bits
    content.extend_from_slice(bytes);
    der_tlv(0x03, &content)
}

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 5);
    out.push(tag);
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xff {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push(((len >> 8) & 0xff) as u8);
        out.push((len & 0xff) as u8);
    }
    out.extend_from_slice(content);
    out
}
