//! QR-bound Noise handshake.
//!
//! The handshake is `XXpsk3`: the PSK from the QR proves possession of the
//! scanned code, and the static keys authenticate both devices. On top of that
//! this module binds the rest of the QR payload through the Noise prologue, so
//! two devices that hold different QR payloads cannot complete a handshake even
//! if they present the same PSK.

use serde::{Deserialize, Serialize};
use snow::{Builder, HandshakeState, TransportState};
use zeroize::Zeroizing;

use crate::identity::DeviceIdentity;
use crate::pairing::{PairingError, PairingPrologue, PairingQr};

pub const NOISE_PARAMS: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
pub const MAX_HANDSHAKE_MESSAGE: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingRole {
    Initiator,
    Responder,
}

impl PairingRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initiator => "initiator",
            Self::Responder => "responder",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HandshakeError {
    #[error("noise error: {0}")]
    Noise(String),
    #[error("pairing payload error: {0}")]
    Pairing(#[from] PairingError),
    #[error("handshake payload error: {0}")]
    Payload(String),
    #[error("handshake is not finished")]
    NotFinished,
    #[error("handshake message exceeds the protocol limit")]
    TooLarge,
}

#[derive(Serialize, Deserialize)]
struct HandshakePayload {
    v: u8,
    dev_id: [u8; 16],
}

impl HandshakePayload {
    fn encode(dev_id: [u8; 16]) -> Result<Vec<u8>, HandshakeError> {
        let mut bytes = Vec::new();
        ciborium::into_writer(
            &Self {
                v: crate::pairing::PROTOCOL_VERSION,
                dev_id,
            },
            &mut bytes,
        )
        .map_err(|error| HandshakeError::Payload(error.to_string()))?;
        if bytes.len() > MAX_HANDSHAKE_MESSAGE {
            return Err(HandshakeError::TooLarge);
        }
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Result<[u8; 16], HandshakeError> {
        let payload: Self = ciborium::from_reader(bytes)
            .map_err(|error| HandshakeError::Payload(error.to_string()))?;
        if payload.v != crate::pairing::PROTOCOL_VERSION {
            return Err(HandshakeError::Payload(format!(
                "unsupported handshake payload version {}",
                payload.v
            )));
        }
        Ok(payload.dev_id)
    }
}

pub struct Handshake {
    state: HandshakeState,
    role: PairingRole,
    peer_dev_id: Option<[u8; 16]>,
}

impl Handshake {
    pub fn new(
        identity: &DeviceIdentity,
        qr: &PairingQr,
        role: PairingRole,
    ) -> Result<Self, HandshakeError> {
        let prologue = PairingPrologue::from_qr(qr)?.to_bytes();
        let psk = Zeroizing::new(qr.psk_bytes()?);
        let params = NOISE_PARAMS
            .parse()
            .map_err(|_| HandshakeError::Noise("invalid noise params".into()))?;
        let secret = Zeroizing::new(identity.secret_bytes());
        let builder = Builder::new(params)
            .local_private_key(&secret[..])
            .psk(3, &psk[..])
            .prologue(&prologue);
        let state = match role {
            PairingRole::Initiator => builder.build_initiator(),
            PairingRole::Responder => builder.build_responder(),
        }
        .map_err(|error| HandshakeError::Noise(error.to_string()))?;
        Ok(Self {
            state,
            role,
            peer_dev_id: None,
        })
    }

    pub fn role(&self) -> PairingRole {
        self.role
    }

    pub fn write(&mut self, dev_id: [u8; 16]) -> Result<Vec<u8>, HandshakeError> {
        let payload = HandshakePayload::encode(dev_id)?;
        let mut message = vec![0u8; MAX_HANDSHAKE_MESSAGE];
        let len = self
            .state
            .write_message(&payload, &mut message)
            .map_err(|error| HandshakeError::Noise(error.to_string()))?;
        message.truncate(len);
        Ok(message)
    }

    /// Reads a handshake message and returns the peer's claimed device ID.
    ///
    /// The claim is only trustworthy once the handshake has finished and the
    /// caller has compared it with the QR it was given.
    pub fn read(&mut self, message: &[u8]) -> Result<[u8; 16], HandshakeError> {
        if message.len() > MAX_HANDSHAKE_MESSAGE {
            return Err(HandshakeError::TooLarge);
        }
        let mut payload = vec![0u8; MAX_HANDSHAKE_MESSAGE];
        let len = self
            .state
            .read_message(message, &mut payload)
            .map_err(|error| HandshakeError::Noise(error.to_string()))?;
        let dev_id = HandshakePayload::decode(&payload[..len])?;
        self.peer_dev_id = Some(dev_id);
        Ok(dev_id)
    }

    pub fn peer_dev_id(&self) -> Option<[u8; 16]> {
        self.peer_dev_id
    }

    pub fn is_finished(&self) -> bool {
        self.state.is_handshake_finished()
    }

    pub fn handshake_hash(&self) -> &[u8] {
        self.state.get_handshake_hash()
    }

    pub fn sas(&self) -> Result<String, HandshakeError> {
        if !self.is_finished() {
            return Err(HandshakeError::NotFinished);
        }
        Ok(crate::pairing::sas_from_handshake_hash(
            self.state.get_handshake_hash(),
        ))
    }

    pub fn remote_static(&self) -> Option<[u8; 32]> {
        self.state
            .get_remote_static()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
    }

    pub fn into_transport(self) -> Result<TransportState, HandshakeError> {
        if !self.is_finished() {
            return Err(HandshakeError::NotFinished);
        }
        self.state
            .into_transport_mode()
            .map_err(|error| HandshakeError::Noise(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::DeviceIdentity;
    use crate::pairing::{LanHint, PairingHints, PairingQr};

    fn qr_for(identity: &DeviceIdentity, exp: u64) -> PairingQr {
        PairingQr::new(
            *identity.dev_id().as_bytes(),
            identity.static_public_bytes(),
            exp,
            PairingHints {
                lan: vec![LanHint {
                    ip: "192.168.1.10".into(),
                    port: 4242,
                }],
                relay: None,
                ble: None,
            },
        )
    }

    fn complete(
        initiator_identity: &DeviceIdentity,
        responder_identity: &DeviceIdentity,
        initiator_qr: &PairingQr,
        responder_qr: &PairingQr,
    ) -> Result<(Handshake, Handshake), HandshakeError> {
        let mut initiator = Handshake::new(
            initiator_identity,
            initiator_qr,
            PairingRole::Initiator,
        )?;
        let mut responder = Handshake::new(
            responder_identity,
            responder_qr,
            PairingRole::Responder,
        )?;

        let first = initiator.write(*initiator_identity.dev_id().as_bytes())?;
        responder.read(&first).expect("read first message");
        let second = responder.write(*responder_identity.dev_id().as_bytes())?;
        initiator.read(&second).expect("read second message");
        let third = initiator.write(*initiator_identity.dev_id().as_bytes())?;
        responder.read(&third).expect("read third message");

        Ok((initiator, responder))
    }

    #[test]
    fn prologue_bound_handshake_completes_with_matching_sas() {
        let initiator = DeviceIdentity::generate();
        let responder = DeviceIdentity::generate();
        let qr = qr_for(&initiator, 1_700_000_120);
        let (initiator_handshake, responder_handshake) =
            complete(&initiator, &responder, &qr, &qr).unwrap();

        assert!(initiator_handshake.is_finished());
        assert!(responder_handshake.is_finished());
        assert_eq!(
            initiator_handshake.sas().unwrap(),
            responder_handshake.sas().unwrap()
        );
        assert_eq!(
            responder_handshake.remote_static().unwrap(),
            initiator.static_public_bytes()
        );
        assert_eq!(
            initiator_handshake.remote_static().unwrap(),
            responder.static_public_bytes()
        );
    }

    #[test]
    fn different_prologues_cannot_complete() {
        let initiator = DeviceIdentity::generate();
        let responder = DeviceIdentity::generate();
        let qr_a = qr_for(&initiator, 1_700_000_120);
        let qr_b = qr_for(&initiator, 1_700_000_121);

        let mut start = Handshake::new(&initiator, &qr_a, PairingRole::Initiator).unwrap();
        let mut accept = Handshake::new(&responder, &qr_b, PairingRole::Responder).unwrap();
        let first = start.write(*initiator.dev_id().as_bytes()).unwrap();
        // The prologue is mixed before the first message, so a different QR is
        // already inconsistent when the responder reads message one.
        assert!(accept.read(&first).is_err());
    }

    #[test]
    fn wrong_psk_fails_without_a_protocol_rewrite() {
        let initiator = DeviceIdentity::generate();
        let responder = DeviceIdentity::generate();
        let mut qr = qr_for(&initiator, 1_700_000_120);
        qr.psk = vec![0x99; 32];
        let mut start =
            Handshake::new(&initiator, &qr_for(&initiator, 1_700_000_120), PairingRole::Initiator)
                .unwrap();
        let mut accept = Handshake::new(&responder, &qr, PairingRole::Responder).unwrap();
        let first = start.write(*initiator.dev_id().as_bytes()).unwrap();
        accept.read(&first).unwrap();
        let second = accept.write(*responder.dev_id().as_bytes()).unwrap();
        start.read(&second).unwrap();
        let third = start.write(*initiator.dev_id().as_bytes()).unwrap();
        // `psk3` mixes the key before the third message, so a wrong PSK is
        // rejected there rather than earlier.
        assert!(accept.read(&third).is_err());
    }

    #[test]
    fn sas_is_unavailable_before_completion() {
        let initiator = DeviceIdentity::generate();
        let qr = qr_for(&initiator, 1_700_000_120);
        let handshake = Handshake::new(&initiator, &qr, PairingRole::Initiator).unwrap();
        assert!(matches!(handshake.sas(), Err(HandshakeError::NotFinished)));
    }
}
