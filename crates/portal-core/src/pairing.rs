use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

pub const PROTOCOL_VERSION: u8 = 1;
pub const PAIRING_TTL_SECS: u64 = 120;
pub const MAX_PAIRING_BYTES: usize = 1024;
pub const PROLOGUE_DOMAIN: &[u8] = b"portal/pairing/v1";

#[derive(Debug, thiserror::Error)]
pub enum PairingError {
    #[error("invalid base64: {0}")]
    Base64(String),
    #[error("invalid cbor: {0}")]
    Cbor(String),
    #[error("unsupported protocol version {0}")]
    Version(u8),
    #[error("pairing payload expired")]
    Expired,
    #[error("invalid field length: {0}")]
    Length(&'static str),
    #[error("pairing payload too large")]
    TooLarge,
    #[error("trailing data after pairing payload")]
    TrailingData,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanHint {
    pub ip: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct PairingHints {
    pub lan: Vec<LanHint>,
    pub relay: Option<String>,
    pub ble: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairingQr {
    pub v: u8,
    pub dev_id: Vec<u8>,
    pub static_pub: Vec<u8>,
    pub psk: Vec<u8>,
    pub exp: u64,
    pub hints: PairingHints,
}

impl PairingQr {
    pub fn new(dev_id: [u8; 16], static_pub: [u8; 32], exp: u64, hints: PairingHints) -> Self {
        let mut psk = vec![0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut psk);
        Self {
            v: PROTOCOL_VERSION,
            dev_id: dev_id.to_vec(),
            static_pub: static_pub.to_vec(),
            psk,
            exp,
            hints,
        }
    }

    pub fn to_cbor(&self) -> Result<Vec<u8>, PairingError> {
        let mut bytes = Vec::new();
        ciborium::into_writer(self, &mut bytes).map_err(|e| PairingError::Cbor(e.to_string()))?;
        if bytes.len() > MAX_PAIRING_BYTES {
            return Err(PairingError::TooLarge);
        }
        Ok(bytes)
    }

    pub fn to_base64url(&self) -> Result<String, PairingError> {
        Ok(URL_SAFE_NO_PAD.encode(self.to_cbor()?))
    }

    pub fn from_base64url(encoded: &str, now: u64) -> Result<Self, PairingError> {
        // 1024 bytes encode to at most 1366 base64url characters. Reject an
        // oversized string before allocating a decode buffer for it.
        if encoded.len() > 1400 {
            return Err(PairingError::TooLarge);
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|e| PairingError::Base64(e.to_string()))?;
        if bytes.len() > MAX_PAIRING_BYTES {
            return Err(PairingError::TooLarge);
        }
        let mut cursor = std::io::Cursor::new(bytes.as_slice());
        let _value: ciborium::value::Value = ciborium::de::from_reader(&mut cursor)
            .map_err(|e| PairingError::Cbor(e.to_string()))?;
        if cursor.position() as usize != bytes.len() {
            return Err(PairingError::TrailingData);
        }
        let qr: Self = ciborium::from_reader(bytes.as_slice())
            .map_err(|e| PairingError::Cbor(e.to_string()))?;
        qr.validate(now)?;
        Ok(qr)
    }

    /// Stable identifier used to enforce single use of a QR payload.
    ///
    /// The value is a hash of the full payload, so storing it reveals nothing
    /// about the PSK while still matching only this exact QR.
    pub fn cache_id(&self) -> Result<[u8; 32], PairingError> {
        let bytes = self.to_cbor()?;
        Ok(*blake3::hash(&bytes).as_bytes())
    }

    pub fn validate(&self, now: u64) -> Result<(), PairingError> {
        self.validate_field_lengths()?;
        if self.exp <= now {
            return Err(PairingError::Expired);
        }
        Ok(())
    }

    pub fn validate_field_lengths(&self) -> Result<(), PairingError> {
        if self.v != PROTOCOL_VERSION {
            return Err(PairingError::Version(self.v));
        }
        if self.dev_id.len() != 16 {
            return Err(PairingError::Length("dev_id"));
        }
        if self.static_pub.len() != 32 {
            return Err(PairingError::Length("static_pub"));
        }
        if self.psk.len() != 32 {
            return Err(PairingError::Length("psk"));
        }
        if let Some(ble) = &self.hints.ble {
            if ble.len() != 8 {
                return Err(PairingError::Length("hints.ble"));
            }
        }
        Ok(())
    }

    pub fn psk_bytes(&self) -> Result<[u8; 32], PairingError> {
        self.psk
            .as_slice()
            .try_into()
            .map_err(|_| PairingError::Length("psk"))
    }

    pub fn dev_id_bytes(&self) -> Result<[u8; 16], PairingError> {
        self.dev_id
            .as_slice()
            .try_into()
            .map_err(|_| PairingError::Length("dev_id"))
    }

    pub fn static_pub_bytes(&self) -> Result<[u8; 32], PairingError> {
        self.static_pub
            .as_slice()
            .try_into()
            .map_err(|_| PairingError::Length("static_pub"))
    }
}

impl Drop for PairingQr {
    fn drop(&mut self) {
        self.psk.zeroize();
    }
}

/// The QR-derived values both devices must feed to the Noise handshake.
///
/// The prologue commits to the protocol version, the initiator's device ID and
/// static key, the expiry, and a digest of the path hints. Both sides derive it
/// from the same QR payload, so a mismatched or edited QR produces different
/// prologues and the handshake fails instead of silently pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingPrologue {
    pub v: u8,
    pub qr_dev_id: [u8; 16],
    pub qr_static_pub: [u8; 32],
    pub exp: u64,
    pub hints_digest: [u8; 32],
}

impl PairingPrologue {
    pub fn from_qr(qr: &PairingQr) -> Result<Self, PairingError> {
        qr.validate_field_lengths()?;
        let mut hints = Vec::new();
        ciborium::into_writer(&qr.hints, &mut hints)
            .map_err(|e| PairingError::Cbor(e.to_string()))?;
        Ok(Self {
            v: qr.v,
            qr_dev_id: qr.dev_id_bytes()?,
            qr_static_pub: qr.static_pub_bytes()?,
            exp: qr.exp,
            hints_digest: *blake3::hash(&hints).as_bytes(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + PROLOGUE_DOMAIN.len() + 1 + 16 + 32 + 8 + 32);
        out.push(PROLOGUE_DOMAIN.len() as u8);
        out.extend_from_slice(PROLOGUE_DOMAIN);
        out.push(self.v);
        out.extend_from_slice(&self.qr_dev_id);
        out.extend_from_slice(&self.qr_static_pub);
        out.extend_from_slice(&self.exp.to_be_bytes());
        out.extend_from_slice(&self.hints_digest);
        out
    }
}

pub fn sas_from_handshake_hash(handshake_hash: &[u8]) -> String {
    use blake2::digest::Digest;
    let mut hasher = blake2::Blake2s256::new();
    hasher.update(handshake_hash);
    let digest = hasher.finalize();
    let value = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{value:06}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qr(exp: u64) -> PairingQr {
        PairingQr::new(
            [1u8; 16],
            [2u8; 32],
            exp,
            PairingHints {
                lan: vec![LanHint {
                    ip: "192.168.1.10".into(),
                    port: 4242,
                }],
                relay: Some("wss://relay.example".into()),
                ble: Some([3u8; 8].to_vec()),
            },
        )
    }

    #[test]
    fn qr_round_trips_without_padding() {
        let encoded = qr(1_700_000_120).to_base64url().unwrap();
        assert!(!encoded.contains('='));
        let decoded = PairingQr::from_base64url(&encoded, 1_700_000_000).unwrap();
        assert_eq!(decoded.dev_id, vec![1u8; 16]);
        assert_eq!(decoded.static_pub, vec![2u8; 32]);
        assert_eq!(decoded.hints.lan[0].port, 4242);
    }

    #[test]
    fn expired_payload_is_rejected() {
        let encoded = qr(1_700_000_000).to_base64url().unwrap();
        assert!(matches!(
            PairingQr::from_base64url(&encoded, 1_700_000_000),
            Err(PairingError::Expired)
        ));
    }

    #[test]
    fn malformed_lengths_are_rejected() {
        let mut value = qr(1_700_000_120);
        value.static_pub.pop();
        assert!(matches!(
            value.validate(1_700_000_000),
            Err(PairingError::Length("static_pub"))
        ));
    }

    #[test]
    fn sas_is_six_decimal_digits() {
        let sas = sas_from_handshake_hash(&[9u8; 32]);
        assert_eq!(sas.len(), 6);
        assert!(sas.chars().all(|c| c.is_ascii_digit()));
    }

    #[test]
    fn oversized_wire_payload_is_rejected_before_decoding() {
        let encoded = "A".repeat(2_000);
        assert!(matches!(
            PairingQr::from_base64url(&encoded, 1_700_000_000),
            Err(PairingError::TooLarge)
        ));
    }

    #[test]
    fn trailing_cbor_data_is_rejected() {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine;
        let mut bytes = qr(1_700_000_120).to_cbor().unwrap();
        bytes.push(0);
        let encoded = URL_SAFE_NO_PAD.encode(bytes);
        assert!(matches!(
            PairingQr::from_base64url(&encoded, 1_700_000_000),
            Err(PairingError::TrailingData)
        ));
    }

    #[test]
    fn prologue_binds_every_qr_field_it_claims() {
        let base = qr(1_700_000_120);
        let base_prologue = PairingPrologue::from_qr(&base).unwrap();

        let mut later = base.clone();
        later.exp += 1;
        assert_ne!(
            PairingPrologue::from_qr(&later).unwrap().to_bytes(),
            base_prologue.to_bytes()
        );

        let mut other_key = base.clone();
        other_key.static_pub = vec![7u8; 32];
        assert_ne!(
            PairingPrologue::from_qr(&other_key).unwrap().to_bytes(),
            base_prologue.to_bytes()
        );

        let mut other_hints = base.clone();
        other_hints.hints.lan.clear();
        assert_ne!(
            PairingPrologue::from_qr(&other_hints).unwrap().to_bytes(),
            base_prologue.to_bytes()
        );

        assert_eq!(
            PairingPrologue::from_qr(&base).unwrap().to_bytes(),
            base_prologue.to_bytes()
        );
    }

    #[test]
    fn cache_id_is_stable_and_payload_specific() {
        let first = qr(1_700_000_120);
        assert_eq!(first.cache_id().unwrap(), first.cache_id().unwrap());
        let mut second = first.clone();
        second.psk = vec![9u8; 32];
        assert_ne!(first.cache_id().unwrap(), second.cache_id().unwrap());
    }
}
