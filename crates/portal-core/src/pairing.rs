use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

pub const PROTOCOL_VERSION: u8 = 1;
pub const PAIRING_TTL_SECS: u64 = 120;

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

    pub fn to_base64url(&self) -> Result<String, PairingError> {
        let mut bytes = Vec::new();
        ciborium::into_writer(self, &mut bytes).map_err(|e| PairingError::Cbor(e.to_string()))?;
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn from_base64url(encoded: &str, now: u64) -> Result<Self, PairingError> {
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|e| PairingError::Base64(e.to_string()))?;
        let qr: Self = ciborium::from_reader(bytes.as_slice())
            .map_err(|e| PairingError::Cbor(e.to_string()))?;
        qr.validate(now)?;
        Ok(qr)
    }

    pub fn validate(&self, now: u64) -> Result<(), PairingError> {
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
        if self.exp <= now {
            return Err(PairingError::Expired);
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
}

impl Drop for PairingQr {
    fn drop(&mut self) {
        self.psk.zeroize();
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
}
