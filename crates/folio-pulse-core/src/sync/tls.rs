use crate::sync::SyncError;
use crate::sync::cert::{DeviceIdentity, cert_sha256_hex};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, verify_tls13_signature};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::version::TLS13;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, PeerIncompatible,
    ServerConfig, SignatureScheme,
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use std::collections::HashSet;
use std::sync::Arc;

/// Builds a TLS 1.3-only `ClientConfig` presenting `identity` as client cert and
/// pinning the remote server strictly to `expected_server_cert_sha256`.
pub fn build_pinned_client_config(
    identity: &DeviceIdentity,
    expected_server_cert_sha256: &str,
) -> Result<Arc<ClientConfig>, SyncError> {
    let provider = ring_provider();
    let verifier = Arc::new(PinnedServerCertVerifier {
        expected_sha256: expected_server_cert_sha256.to_ascii_lowercase(),
        algs: provider.signature_verification_algorithms,
    });
    let (cert_chain, key_der) = identity_cert_and_key(identity);

    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])
        .map_err(|e| SyncError::Tls(format!("TLS 1.3 client versions: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(cert_chain, key_der)
        .map_err(|e| SyncError::Tls(format!("client identity cert/key: {e}")))?;

    Ok(Arc::new(config))
}

/// Builds a TLS 1.3-only `ServerConfig` accepting ONLY client certificates whose
/// SHA-256 fingerprint is present in `allowed_peer_fingerprints` (Normal Sync Mode).
pub fn build_sync_server_config(
    identity: &DeviceIdentity,
    allowed_peer_fingerprints: HashSet<String>,
) -> Result<Arc<ServerConfig>, SyncError> {
    let provider = ring_provider();
    let allowed = allowed_peer_fingerprints
        .into_iter()
        .map(|fp| fp.to_ascii_lowercase())
        .collect();
    let verifier = Arc::new(PinnedClientCertVerifier {
        allowed_sha256: allowed,
        allow_any_for_pairing: false,
        algs: provider.signature_verification_algorithms,
    });
    build_server_config_with_verifier(identity, provider, verifier)
}

/// Builds a TLS 1.3-only `ServerConfig` for one-time Pairing Mode:
/// still requires client Ed25519 proof-of-possession via mTLS, while application-level
/// `PairingSession` authenticates the ephemeral 256-bit QR token & binds the client cert.
pub fn build_pairing_server_config(identity: &DeviceIdentity) -> Result<Arc<ServerConfig>, SyncError> {
    let provider = ring_provider();
    let verifier = Arc::new(PinnedClientCertVerifier {
        allowed_sha256: HashSet::new(),
        allow_any_for_pairing: true,
        algs: provider.signature_verification_algorithms,
    });
    build_server_config_with_verifier(identity, provider, verifier)
}

/// Synthetic SNI placeholder used for pinned mTLS connections (never resolved via DNS).
pub fn pinned_server_name() -> ServerName<'static> {
    ServerName::try_from("foliopulse.local").expect("valid static SNI")
}

/// Intentionally uses `ring` (shared with `ureq` and cross-compiles cleanly to Android NDK).
#[allow(deprecated)]
fn ring_provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn identity_cert_and_key(
    identity: &DeviceIdentity,
) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
    let cert = CertificateDer::from(identity.cert_der.clone());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_pkcs8_der.clone()));
    (vec![cert], key)
}

fn build_server_config_with_verifier(
    identity: &DeviceIdentity,
    provider: Arc<CryptoProvider>,
    verifier: Arc<dyn ClientCertVerifier>,
) -> Result<Arc<ServerConfig>, SyncError> {
    let (cert_chain, key_der) = identity_cert_and_key(identity);
    let config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])
        .map_err(|e| SyncError::Tls(format!("TLS 1.3 server versions: {e}")))?
        .with_client_cert_verifier(verifier)
        .with_single_cert(cert_chain, key_der)
        .map_err(|e| SyncError::Tls(format!("server identity cert/key: {e}")))?;
    Ok(Arc::new(config))
}

#[derive(Debug)]
struct PinnedServerCertVerifier {
    expected_sha256: String,
    algs: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedServerCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let actual = cert_sha256_hex(end_entity.as_ref());
        if actual == self.expected_sha256 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::UnknownIssuer,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::PeerIncompatible(
            PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

#[derive(Debug)]
struct PinnedClientCertVerifier {
    allowed_sha256: HashSet<String>,
    allow_any_for_pairing: bool,
    algs: WebPkiSupportedAlgorithms,
}

impl ClientCertVerifier for PinnedClientCertVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        if self.allow_any_for_pairing {
            return Ok(ClientCertVerified::assertion());
        }
        let actual = cert_sha256_hex(end_entity.as_ref());
        if self.allowed_sha256.contains(&actual) {
            Ok(ClientCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::UnknownIssuer,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::PeerIncompatible(
            PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }
}
