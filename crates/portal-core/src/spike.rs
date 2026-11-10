use snow::{Builder, HandshakeState};
use std::time::Instant;

use crate::pairing::sas_from_handshake_hash;

/// Kept as the Phase 0 evidence name; the production handshake uses the same
/// parameters through [`crate::handshake::NOISE_PARAMS`].
pub const SPIKE_NOISE_PARAMS: &str = crate::handshake::NOISE_PARAMS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingSpikeResult {
    pub sas: String,
    pub handshake_hash_hex: String,
    pub messages: u32,
    pub both_finished: bool,
    pub elapsed_micros: u128,
}

#[derive(Debug, thiserror::Error)]
pub enum SpikeError {
    #[error("noise error: {0}")]
    Noise(String),
}

fn build_pair() -> Result<(HandshakeState, HandshakeState), SpikeError> {
    let params: snow::params::NoiseParams = SPIKE_NOISE_PARAMS
        .parse()
        .map_err(|_| SpikeError::Noise("invalid noise params".into()))?;
    let psk = [0x42u8; 32];
    let initiator = Builder::new(params.clone())
        .local_private_key(&[0x11u8; 32])
        .psk(3, &psk)
        .build_initiator()
        .map_err(|e| SpikeError::Noise(e.to_string()))?;
    let responder = Builder::new(params)
        .local_private_key(&[0x22u8; 32])
        .psk(3, &psk)
        .build_responder()
        .map_err(|e| SpikeError::Noise(e.to_string()))?;
    Ok((initiator, responder))
}

pub fn run_pairing_spike() -> Result<PairingSpikeResult, SpikeError> {
    let started = Instant::now();
    let (mut initiator, mut responder) = build_pair()?;
    let mut message = vec![0u8; 65_535];
    let mut payload = vec![0u8; 65_535];

    let len = initiator
        .write_message(&[], &mut message)
        .map_err(|e| SpikeError::Noise(e.to_string()))?;
    responder
        .read_message(&message[..len], &mut payload)
        .map_err(|e| SpikeError::Noise(e.to_string()))?;

    let len = responder
        .write_message(&[], &mut message)
        .map_err(|e| SpikeError::Noise(e.to_string()))?;
    initiator
        .read_message(&message[..len], &mut payload)
        .map_err(|e| SpikeError::Noise(e.to_string()))?;

    let len = initiator
        .write_message(&[], &mut message)
        .map_err(|e| SpikeError::Noise(e.to_string()))?;
    responder
        .read_message(&message[..len], &mut payload)
        .map_err(|e| SpikeError::Noise(e.to_string()))?;

    let initiator_hash = initiator.get_handshake_hash().to_vec();
    let responder_hash = responder.get_handshake_hash().to_vec();
    if initiator_hash != responder_hash {
        return Err(SpikeError::Noise("handshake hash mismatch".into()));
    }

    Ok(PairingSpikeResult {
        sas: sas_from_handshake_hash(&initiator_hash),
        handshake_hash_hex: hex::encode(&initiator_hash),
        messages: 3,
        both_finished: initiator.is_handshake_finished() && responder.is_handshake_finished(),
        elapsed_micros: started.elapsed().as_micros(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xxpsk3_handshake_completes_and_derives_matching_sas() {
        let result = run_pairing_spike().unwrap();
        assert!(result.both_finished);
        assert_eq!(result.messages, 3);
        assert_eq!(result.sas.len(), 6);
        assert_eq!(result.handshake_hash_hex.len(), 64);
    }

    #[test]
    fn wrong_psk_aborts_handshake() {
        let params: snow::params::NoiseParams = SPIKE_NOISE_PARAMS.parse().unwrap();
        let mut initiator = Builder::new(params.clone())
            .local_private_key(&[0x11u8; 32])
            .psk(3, &[1u8; 32])
            .build_initiator()
            .unwrap();
        let mut responder = Builder::new(params)
            .local_private_key(&[0x22u8; 32])
            .psk(3, &[2u8; 32])
            .build_responder()
            .unwrap();
        let mut message = vec![0u8; 65_535];
        let mut payload = vec![0u8; 65_535];
        let len = initiator.write_message(&[], &mut message).unwrap();
        responder
            .read_message(&message[..len], &mut payload)
            .unwrap();
        let len = responder.write_message(&[], &mut message).unwrap();
        initiator
            .read_message(&message[..len], &mut payload)
            .unwrap();
        let len = initiator.write_message(&[], &mut message).unwrap();
        assert!(responder
            .read_message(&message[..len], &mut payload)
            .is_err());
    }
}
