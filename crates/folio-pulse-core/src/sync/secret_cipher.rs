use crate::ports::repository::RepoError;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};

pub const SECRET_KEY_LEN: usize = 32;
pub const AAD_SYNC_IDENTITY_KEY: &[u8] = b"sync_identity:key_pkcs8_der";
pub const AAD_SETTINGS_EULERPOOL_KEY: &[u8] = b"settings:eulerpool_api_key";
pub const AAD_SETTINGS_COINGECKO_KEY: &[u8] = b"settings:coingecko_api_key";

const BLOB_MAGIC: &[u8; 6] = b"FPENC1";
const TEXT_PREFIX: &str = "fpenc1:";

/// Envelope cipher (AES-256-GCM via `ring`) used to seal sensitive local secrets
/// (Ed25519 device private key and optional market-data API keys) at rest in SQLite
/// when the host platform supplies a hardware-backed Data Encryption Key (e.g. Android KeyStore).
pub struct SecretCipher {
    key: LessSafeKey,
    rng: SystemRandom,
}

impl SecretCipher {
    pub fn from_bytes(key_bytes: &[u8]) -> Result<Self, RepoError> {
        if key_bytes.len() != SECRET_KEY_LEN {
            return Err(RepoError::Storage(format!(
                "secret key must be exactly {SECRET_KEY_LEN} bytes (got {})",
                key_bytes.len()
            )));
        }
        let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
            .map_err(|_| RepoError::Storage("failed to initialize AES-256-GCM key".into()))?;
        Ok(Self {
            key: LessSafeKey::new(unbound),
            rng: SystemRandom::new(),
        })
    }

    pub fn is_sealed_bytes(data: &[u8]) -> bool {
        data.starts_with(BLOB_MAGIC)
    }

    pub fn is_sealed_text(data: &str) -> bool {
        data.starts_with(TEXT_PREFIX)
    }

    pub fn seal_bytes(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, RepoError> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        self.rng
            .fill(&mut nonce_bytes)
            .map_err(|_| RepoError::Storage("CSPRNG failure generating AES-GCM nonce".into()))?;

        let mut in_out = plaintext.to_vec();
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(aad),
                &mut in_out,
            )
            .map_err(|_| RepoError::Storage("AES-256-GCM seal failed".into()))?;

        let mut out = Vec::with_capacity(BLOB_MAGIC.len() + NONCE_LEN + in_out.len());
        out.extend_from_slice(BLOB_MAGIC);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&in_out);
        Ok(out)
    }

    pub fn unseal_bytes(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, RepoError> {
        let rest = sealed
            .strip_prefix(BLOB_MAGIC)
            .ok_or_else(|| RepoError::Storage("missing FPENC1 header on sealed secret".into()))?;
        if rest.len() < NONCE_LEN + AES_256_GCM.tag_len() {
            return Err(RepoError::Storage("truncated sealed secret blob".into()));
        }

        let mut nonce_bytes = [0u8; NONCE_LEN];
        nonce_bytes.copy_from_slice(&rest[..NONCE_LEN]);
        let mut ciphertext = rest[NONCE_LEN..].to_vec();
        let plaintext = self
            .key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(aad),
                &mut ciphertext,
            )
            .map_err(|_| {
                RepoError::Storage(
                    "failed to decrypt sealed secret (wrong key or tampered ciphertext)".into(),
                )
            })?;
        Ok(plaintext.to_vec())
    }

    pub fn seal_text(&self, aad: &[u8], plaintext: &str) -> Result<String, RepoError> {
        if plaintext.is_empty() {
            return Ok(String::new());
        }
        let sealed = self.seal_bytes(aad, plaintext.as_bytes())?;
        // Strip BLOB_MAGIC inside base64 payload since TEXT_PREFIX identifies format.
        let encoded = URL_SAFE_NO_PAD.encode(&sealed[BLOB_MAGIC.len()..]);
        Ok(format!("{TEXT_PREFIX}{encoded}"))
    }

    pub fn unseal_text(&self, aad: &[u8], sealed_text: &str) -> Result<String, RepoError> {
        let encoded = sealed_text
            .strip_prefix(TEXT_PREFIX)
            .ok_or_else(|| RepoError::Storage("missing fpenc1: prefix on sealed text".into()))?;
        let raw = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| RepoError::Storage("invalid base64url in sealed text secret".into()))?;

        let mut framed = Vec::with_capacity(BLOB_MAGIC.len() + raw.len());
        framed.extend_from_slice(BLOB_MAGIC);
        framed.extend_from_slice(&raw);
        let plaintext_bytes = self.unseal_bytes(aad, &framed)?;
        String::from_utf8(plaintext_bytes)
            .map_err(|_| RepoError::Storage("sealed text secret is not valid UTF-8".into()))
    }
}
