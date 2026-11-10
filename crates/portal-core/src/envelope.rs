//! Authenticated message envelopes on top of the Noise transport state.
//!
//! Every application message carries a version, a session epoch, and a
//! monotonically increasing counter inside the encrypted payload. The receiver
//! rejects messages from a different epoch, replays, and counters older than
//! the replay window. Rekeying creates a new session with the next epoch; the
//! byte and time thresholds are taken from [`SessionLimits`].

use snow::TransportState;

use crate::session::{SessionLimits, REPLAY_WINDOW};

pub const ENVELOPE_VERSION: u8 = 1;
pub const ENVELOPE_HEADER_LEN: usize = 1 + 4 + 8;
/// Noise transport messages are capped at 65535 bytes, including the 16-byte
/// tag. The plaintext is held below that so a full chunk always fits.
pub const MAX_ENVELOPE_PAYLOAD: usize = 60 * 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EnvelopeError {
    #[error("envelope payload exceeds the protocol limit")]
    TooLarge,
    #[error("envelope encryption failed")]
    Encrypt,
    #[error("envelope decryption or authentication failed")]
    Decrypt,
    #[error("unsupported envelope version {0}")]
    Version(u8),
    #[error("message belongs to a different session epoch")]
    EpochMismatch,
    #[error("message counter was already used or is too old")]
    Replay,
    #[error("session must be rekeyed before more data can be sent")]
    RekeyRequired,
}

const WINDOW_WORDS: usize = REPLAY_WINDOW as usize / 64;

/// Sliding-window replay protection for message counters.
///
/// `bit 0` represents the highest counter seen so far; a message may arrive out
/// of order as long as it falls inside the window and has not been seen.
pub struct ReplayWindow {
    highest: Option<u64>,
    bits: [u64; WINDOW_WORDS],
}

impl ReplayWindow {
    pub fn new() -> Self {
        Self {
            highest: None,
            bits: [0; WINDOW_WORDS],
        }
    }

    pub fn check_and_record(&mut self, counter: u64) -> bool {
        match self.highest {
            None => {
                self.highest = Some(counter);
                self.bits = [0; WINDOW_WORDS];
                self.set(0);
                true
            }
            Some(highest) if counter > highest => {
                self.shift(counter - highest);
                self.highest = Some(counter);
                self.set(0);
                true
            }
            Some(highest) => {
                let age = highest - counter;
                if age >= REPLAY_WINDOW {
                    return false;
                }
                let index = age as usize;
                if self.get(index) {
                    return false;
                }
                self.set(index);
                true
            }
        }
    }

    fn get(&self, index: usize) -> bool {
        self.bits[index / 64] & (1 << (index % 64)) != 0
    }

    fn set(&mut self, index: usize) {
        self.bits[index / 64] |= 1 << (index % 64);
    }

    fn shift(&mut self, shift: u64) {
        if shift >= REPLAY_WINDOW {
            self.bits = [0; WINDOW_WORDS];
            return;
        }
        let shift = shift as usize;
        let words = shift / 64;
        let remaining = shift % 64;
        if words > 0 {
            for index in (0..WINDOW_WORDS).rev() {
                self.bits[index] = if index >= words {
                    self.bits[index - words]
                } else {
                    0
                };
            }
        }
        if remaining > 0 {
            for index in (1..WINDOW_WORDS).rev() {
                self.bits[index] =
                    (self.bits[index] << remaining) | (self.bits[index - 1] >> (64 - remaining));
            }
            self.bits[0] <<= remaining;
        }
    }
}

impl Default for ReplayWindow {
    fn default() -> Self {
        Self::new()
    }
}

pub struct SecureSession {
    transport: TransportState,
    epoch: u32,
    send_counter: u64,
    recv_window: ReplayWindow,
    limits: SessionLimits,
}

impl SecureSession {
    pub fn new(transport: TransportState, epoch: u32) -> Self {
        Self {
            transport,
            epoch,
            send_counter: 0,
            recv_window: ReplayWindow::new(),
            limits: SessionLimits::new(),
        }
    }

    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    pub fn rekey_required(&self) -> bool {
        self.limits.rekey_required()
    }

    pub fn record_elapsed(&mut self, seconds: u64) {
        self.limits.record(0, seconds);
    }

    /// Replaces the transport state with a freshly handshaked one and advances
    /// the epoch. Messages from the previous epoch are rejected afterwards.
    pub fn rekey(self, transport: TransportState) -> Self {
        let next = self.epoch.saturating_add(1);
        Self::new(transport, next)
    }

    pub fn seal(&mut self, payload: &[u8]) -> Result<Vec<u8>, EnvelopeError> {
        if payload.len() > MAX_ENVELOPE_PAYLOAD {
            return Err(EnvelopeError::TooLarge);
        }
        if self.limits.rekey_required() {
            return Err(EnvelopeError::RekeyRequired);
        }
        if self.send_counter == u64::MAX {
            return Err(EnvelopeError::RekeyRequired);
        }

        let mut plaintext = Vec::with_capacity(ENVELOPE_HEADER_LEN + payload.len());
        plaintext.push(ENVELOPE_VERSION);
        plaintext.extend_from_slice(&self.epoch.to_be_bytes());
        plaintext.extend_from_slice(&self.send_counter.to_be_bytes());
        plaintext.extend_from_slice(payload);

        let mut ciphertext = vec![0u8; plaintext.len() + 16];
        let len = self
            .transport
            .write_message(&plaintext, &mut ciphertext)
            .map_err(|_| EnvelopeError::Encrypt)?;
        ciphertext.truncate(len);
        self.send_counter += 1;
        self.limits.record(len as u64, 0);
        Ok(ciphertext)
    }

    pub fn open(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, EnvelopeError> {
        if ciphertext.len() < 16 {
            return Err(EnvelopeError::Decrypt);
        }
        let mut plaintext = vec![0u8; ciphertext.len()];
        let len = self
            .transport
            .read_message(ciphertext, &mut plaintext)
            .map_err(|_| EnvelopeError::Decrypt)?;
        plaintext.truncate(len);
        self.limits.record(ciphertext.len() as u64, 0);

        if plaintext.len() < ENVELOPE_HEADER_LEN {
            return Err(EnvelopeError::Decrypt);
        }
        let version = plaintext[0];
        if version != ENVELOPE_VERSION {
            return Err(EnvelopeError::Version(version));
        }
        let epoch = u32::from_be_bytes([plaintext[1], plaintext[2], plaintext[3], plaintext[4]]);
        if epoch != self.epoch {
            return Err(EnvelopeError::EpochMismatch);
        }
        let counter = u64::from_be_bytes(
            plaintext[5..13]
                .try_into()
                .expect("counter slice is eight bytes"),
        );
        if !self.recv_window.check_and_record(counter) {
            return Err(EnvelopeError::Replay);
        }
        Ok(plaintext[ENVELOPE_HEADER_LEN..].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::{Handshake, PairingRole};
    use crate::identity::DeviceIdentity;
    use crate::pairing::{PairingHints, PairingQr};
    use crate::session::REKEY_SECONDS;

    fn transports() -> (snow::TransportState, snow::TransportState) {
        let initiator_identity = DeviceIdentity::generate();
        let responder_identity = DeviceIdentity::generate();
        let qr = PairingQr::new(
            *initiator_identity.dev_id().as_bytes(),
            initiator_identity.static_public_bytes(),
            1_700_000_120,
            PairingHints::default(),
        );
        let mut initiator =
            Handshake::new(&initiator_identity, &qr, PairingRole::Initiator).unwrap();
        let mut responder =
            Handshake::new(&responder_identity, &qr, PairingRole::Responder).unwrap();

        let first = initiator
            .write(*initiator_identity.dev_id().as_bytes())
            .unwrap();
        responder.read(&first).unwrap();
        let second = responder
            .write(*responder_identity.dev_id().as_bytes())
            .unwrap();
        initiator.read(&second).unwrap();
        let third = initiator
            .write(*initiator_identity.dev_id().as_bytes())
            .unwrap();
        responder.read(&third).unwrap();

        (
            initiator.into_transport().unwrap(),
            responder.into_transport().unwrap(),
        )
    }

    fn sessions() -> (SecureSession, SecureSession) {
        let (initiator, responder) = transports();
        (
            SecureSession::new(initiator, 0),
            SecureSession::new(responder, 0),
        )
    }

    #[test]
    fn round_trips_a_payload() {
        let (mut sender, mut receiver) = sessions();
        let ciphertext = sender.seal(b"phase one").unwrap();
        assert_eq!(receiver.open(&ciphertext).unwrap(), b"phase one");
    }

    #[test]
    fn rejects_a_replayed_ciphertext() {
        let (mut sender, mut receiver) = sessions();
        let ciphertext = sender.seal(b"once").unwrap();
        assert!(receiver.open(&ciphertext).is_ok());
        assert!(receiver.open(&ciphertext).is_err());
    }

    #[test]
    fn rejects_tampered_ciphertext() {
        let (mut sender, mut receiver) = sessions();
        let mut ciphertext = sender.seal(b"tamper").unwrap();
        let last = ciphertext.len() - 1;
        ciphertext[last] ^= 0x01;
        assert_eq!(receiver.open(&ciphertext), Err(EnvelopeError::Decrypt));
    }

    #[test]
    fn rejects_a_message_from_another_epoch() {
        let (initiator, responder) = transports();
        let mut sender = SecureSession::new(initiator, 0);
        let mut receiver = SecureSession::new(responder, 1);
        let ciphertext = sender.seal(b"stale epoch").unwrap();
        assert_eq!(
            receiver.open(&ciphertext),
            Err(EnvelopeError::EpochMismatch)
        );
    }

    #[test]
    fn rejects_oversized_payloads() {
        let (mut sender, _receiver) = sessions();
        assert_eq!(
            sender.seal(&vec![0u8; MAX_ENVELOPE_PAYLOAD + 1]),
            Err(EnvelopeError::TooLarge)
        );
    }

    #[test]
    fn requires_rekey_after_the_time_threshold() {
        let (mut sender, _receiver) = sessions();
        assert!(!sender.rekey_required());
        sender.record_elapsed(REKEY_SECONDS);
        assert!(sender.rekey_required());
        assert_eq!(sender.seal(b"late"), Err(EnvelopeError::RekeyRequired));
    }

    #[test]
    fn rekey_advances_the_epoch() {
        let (sender, receiver) = sessions();
        let rekeyed = sender.rekey(receiver.transport);
        assert_eq!(rekeyed.epoch(), 1);
    }

    #[test]
    fn window_accepts_reordering_and_rejects_duplicates() {
        let mut window = ReplayWindow::new();
        assert!(window.check_and_record(0));
        assert!(window.check_and_record(2));
        assert!(window.check_and_record(1));
        assert!(!window.check_and_record(1));
        assert!(window.check_and_record(3));
        assert!(!window.check_and_record(0));
    }

    #[test]
    fn window_rejects_counters_older_than_the_window() {
        let mut window = ReplayWindow::new();
        assert!(window.check_and_record(REPLAY_WINDOW + 10));
        assert!(!window.check_and_record(1));
        assert!(window.check_and_record(REPLAY_WINDOW + 5));
    }

    #[test]
    fn window_survives_a_large_forward_jump() {
        let mut window = ReplayWindow::new();
        assert!(window.check_and_record(1));
        assert!(window.check_and_record(10_000));
        assert!(!window.check_and_record(1));
        assert!(window.check_and_record(9_999));
    }
}
