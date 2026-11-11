//! Pairing flow: handshake, SAS confirmation, and peer creation.
//!
//! A peer record is produced only by [`PairingFlow::confirm`] after the user
//! has compared the six-digit SAS displayed on both devices. The flow also
//! enforces message order and checks the peer identity against the QR that
//! started the pairing.

use crate::envelope::SecureSession;
use crate::handshake::{Handshake, HandshakeError, PairingRole};
use crate::identity::DeviceIdentity;
use crate::pairing::{PairingError, PairingQr};
use crate::replay::{ReplayCache, ReplayError};
use crate::transport::PeerRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingPhase {
    AwaitingHandshake,
    AwaitingConfirmation,
    Confirmed,
    Failed,
}

#[derive(Debug, thiserror::Error)]
pub enum PairingFlowError {
    #[error("pairing payload error: {0}")]
    Pairing(#[from] PairingError),
    #[error("handshake error: {0}")]
    Handshake(#[from] HandshakeError),
    #[error("replay protection: {0}")]
    Replay(#[from] ReplayError),
    #[error("the pairing payload does not belong to this device")]
    IdentityMismatch,
    #[error("peer identity does not match the pairing payload")]
    PeerMismatch,
    #[error("pairing is not expecting a handshake message")]
    NotAwaitingHandshake,
    #[error("pairing is not awaiting SAS confirmation")]
    NotAwaitingConfirmation,
    #[error("SAS does not match")]
    SasMismatch,
    #[error("pairing has not been confirmed")]
    NotConfirmed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedPeer {
    pub dev_id: [u8; 16],
    pub static_pub: [u8; 32],
    pub sas: String,
}

impl ConfirmedPeer {
    pub fn to_record(&self) -> PeerRecord {
        PeerRecord {
            dev_id: self.dev_id,
            static_pub: self.static_pub,
        }
    }
}

impl std::fmt::Debug for PairingFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingFlow")
            .field("role", &self.role)
            .field("phase", &self.phase)
            .field("sas", &self.sas)
            .finish_non_exhaustive()
    }
}

pub struct PairingFlow {
    role: PairingRole,
    local_dev_id: [u8; 16],
    handshake: Handshake,
    qr: PairingQr,
    phase: PairingPhase,
    sas: Option<String>,
    peer: Option<ConfirmedPeer>,
    messages_written: u8,
    messages_read: u8,
}

impl PairingFlow {
    /// Starts a pairing from a QR payload this device generated.
    pub fn initiator(
        identity: &DeviceIdentity,
        qr: PairingQr,
        now: u64,
    ) -> Result<Self, PairingFlowError> {
        qr.validate(now)?;
        if qr.dev_id_bytes()? != *identity.dev_id().as_bytes()
            || qr.static_pub_bytes()? != identity.static_public_bytes()
        {
            return Err(PairingFlowError::IdentityMismatch);
        }
        Self::build(identity, qr, PairingRole::Initiator)
    }

    /// Accepts a scanned QR payload.
    ///
    /// The payload is consumed from the replay cache before any handshake work,
    /// so two concurrent attempts with the same QR cannot both proceed.
    pub fn responder(
        identity: &DeviceIdentity,
        qr: PairingQr,
        now: u64,
        replay: &mut ReplayCache,
    ) -> Result<Self, PairingFlowError> {
        qr.validate(now)?;
        replay.consume(qr.cache_id()?, now)?;
        Self::build(identity, qr, PairingRole::Responder)
    }

    fn build(
        identity: &DeviceIdentity,
        qr: PairingQr,
        role: PairingRole,
    ) -> Result<Self, PairingFlowError> {
        let handshake = Handshake::new(identity, &qr, role)?;
        Ok(Self {
            role,
            local_dev_id: *identity.dev_id().as_bytes(),
            handshake,
            qr,
            phase: PairingPhase::AwaitingHandshake,
            sas: None,
            peer: None,
            messages_written: 0,
            messages_read: 0,
        })
    }

    pub fn role(&self) -> PairingRole {
        self.role
    }

    pub fn phase(&self) -> PairingPhase {
        self.phase
    }

    pub fn sas(&self) -> Option<&str> {
        self.sas.as_deref()
    }

    /// The authenticated peer, available once the SAS has been confirmed.
    pub fn confirmed_peer(&self) -> Option<ConfirmedPeer> {
        if self.phase == PairingPhase::Confirmed {
            self.peer.clone()
        } else {
            None
        }
    }

    pub fn qr(&self) -> &PairingQr {
        &self.qr
    }

    fn can_write(&self) -> bool {
        match self.role {
            PairingRole::Initiator => self.messages_written == self.messages_read,
            PairingRole::Responder => self.messages_written < self.messages_read,
        }
    }

    fn can_read(&self) -> bool {
        match self.role {
            PairingRole::Initiator => self.messages_read < self.messages_written,
            PairingRole::Responder => self.messages_read == self.messages_written,
        }
    }

    /// Produces the next handshake message for this side.
    pub fn write(&mut self) -> Result<Vec<u8>, PairingFlowError> {
        if self.phase != PairingPhase::AwaitingHandshake || !self.can_write() {
            return Err(PairingFlowError::NotAwaitingHandshake);
        }
        let message = self.handshake.write(self.local_dev_id)?;
        self.messages_written += 1;
        if self.handshake.is_finished() {
            self.finish()?;
        }
        Ok(message)
    }

    pub fn read(&mut self, message: &[u8]) -> Result<(), PairingFlowError> {
        if self.phase != PairingPhase::AwaitingHandshake || !self.can_read() {
            return Err(PairingFlowError::NotAwaitingHandshake);
        }
        self.handshake.read(message)?;
        self.messages_read += 1;
        if self.handshake.is_finished() {
            self.finish()?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), PairingFlowError> {
        let sas = self.handshake.sas()?;
        let peer_dev_id = match self.handshake.peer_dev_id() {
            Some(dev_id) => dev_id,
            None => {
                self.phase = PairingPhase::Failed;
                return Err(PairingFlowError::PeerMismatch);
            }
        };
        let peer_static = match self.handshake.remote_static() {
            Some(static_pub) => static_pub,
            None => {
                self.phase = PairingPhase::Failed;
                return Err(PairingFlowError::PeerMismatch);
            }
        };

        // The QR is the initiator's own claim. A responder must confirm that the
        // key and device ID proven by the handshake are the ones it scanned.
        if self.role == PairingRole::Responder
            && (peer_dev_id != self.qr.dev_id_bytes()?
                || peer_static != self.qr.static_pub_bytes()?)
        {
            self.phase = PairingPhase::Failed;
            return Err(PairingFlowError::PeerMismatch);
        }

        self.sas = Some(sas.clone());
        self.peer = Some(ConfirmedPeer {
            dev_id: peer_dev_id,
            static_pub: peer_static,
            sas,
        });
        self.phase = PairingPhase::AwaitingConfirmation;
        Ok(())
    }

    /// Completes pairing with the SAS the user read on the *other* device.
    ///
    /// The peer is returned only if the values are equal; a mismatch fails the
    /// flow and discards the peer.
    pub fn confirm(&mut self, peer_sas: &str) -> Result<ConfirmedPeer, PairingFlowError> {
        if self.phase != PairingPhase::AwaitingConfirmation {
            return Err(PairingFlowError::NotAwaitingConfirmation);
        }
        let expected = self.sas.as_deref().unwrap_or_default();
        if !sas_matches(expected, peer_sas) {
            self.phase = PairingPhase::Failed;
            self.peer = None;
            return Err(PairingFlowError::SasMismatch);
        }
        self.phase = PairingPhase::Confirmed;
        Ok(self.peer.clone().expect("peer set with SAS"))
    }

    /// Converts a confirmed pairing into an authenticated message session.
    ///
    /// Only available after [`Self::confirm`] succeeded, so no application
    /// data can flow over a channel whose SAS the user has not checked.
    pub fn into_session(self) -> Result<SecureSession, PairingFlowError> {
        if self.phase != PairingPhase::Confirmed {
            return Err(PairingFlowError::NotConfirmed);
        }
        let transport = self.handshake.into_transport()?;
        Ok(SecureSession::new(transport, 0))
    }

    pub fn reject(&mut self) {
        if self.phase != PairingPhase::Confirmed {
            self.phase = PairingPhase::Failed;
            self.peer = None;
            self.sas = None;
        }
    }
}

fn sas_matches(expected: &str, received: &str) -> bool {
    let expected = expected.as_bytes();
    let received = received.as_bytes();
    if expected.len() != received.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in expected.iter().zip(received.iter()) {
        difference |= a ^ b;
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pairing::PairingHints;
    use crate::replay::ReplayCache;

    const NOW: u64 = 1_700_000_000;

    fn qr_for(identity: &DeviceIdentity) -> PairingQr {
        PairingQr::new(
            *identity.dev_id().as_bytes(),
            identity.static_public_bytes(),
            NOW + 120,
            PairingHints::default(),
        )
    }

    struct Pair {
        initiator: PairingFlow,
        responder: PairingFlow,
        initiator_identity: DeviceIdentity,
        responder_identity: DeviceIdentity,
    }

    fn started_pair() -> Pair {
        let initiator_identity = DeviceIdentity::generate();
        let responder_identity = DeviceIdentity::generate();
        let qr = qr_for(&initiator_identity);
        let mut cache = ReplayCache::new();
        let initiator = PairingFlow::initiator(&initiator_identity, qr.clone(), NOW).unwrap();
        let responder = PairingFlow::responder(&responder_identity, qr, NOW, &mut cache).unwrap();
        Pair {
            initiator,
            responder,
            initiator_identity,
            responder_identity,
        }
    }

    fn complete_handshake(pair: &mut Pair) {
        let first = pair.initiator.write().unwrap();
        pair.responder.read(&first).unwrap();
        let second = pair.responder.write().unwrap();
        pair.initiator.read(&second).unwrap();
        let third = pair.initiator.write().unwrap();
        pair.responder.read(&third).unwrap();
    }

    #[test]
    fn confirmed_pairing_binds_both_identities() {
        let mut pair = started_pair();
        complete_handshake(&mut pair);

        assert_eq!(pair.initiator.phase(), PairingPhase::AwaitingConfirmation);
        assert_eq!(pair.responder.phase(), PairingPhase::AwaitingConfirmation);
        let initiator_sas = pair.initiator.sas().unwrap().to_string();
        let responder_sas = pair.responder.sas().unwrap().to_string();
        assert_eq!(initiator_sas, responder_sas);

        // Each user types the code shown on the other device.
        let responder_view = pair.responder.confirm(&initiator_sas).unwrap();
        let initiator_view = pair.initiator.confirm(&responder_sas).unwrap();

        assert_eq!(
            responder_view.dev_id,
            *pair.initiator_identity.dev_id().as_bytes()
        );
        assert_eq!(
            responder_view.static_pub,
            pair.initiator_identity.static_public_bytes()
        );
        assert_eq!(
            initiator_view.dev_id,
            *pair.responder_identity.dev_id().as_bytes()
        );
        assert_eq!(
            initiator_view.static_pub,
            pair.responder_identity.static_public_bytes()
        );
        assert_eq!(pair.initiator.phase(), PairingPhase::Confirmed);
        assert_eq!(pair.responder.phase(), PairingPhase::Confirmed);
        assert_eq!(
            initiator_view.to_record(),
            PeerRecord {
                dev_id: *pair.responder_identity.dev_id().as_bytes(),
                static_pub: pair.responder_identity.static_public_bytes(),
            }
        );
    }

    #[test]
    fn session_requires_confirmation_then_carries_messages() {
        let mut pair = started_pair();
        complete_handshake(&mut pair);
        let sas = pair.initiator.sas().unwrap().to_string();

        // Handshake finished but SAS not yet confirmed: no session.
        let unconfirmed = {
            let mut other = started_pair();
            complete_handshake(&mut other);
            other.initiator
        };
        assert!(matches!(
            unconfirmed.into_session(),
            Err(PairingFlowError::NotConfirmed)
        ));

        pair.initiator.confirm(&sas).unwrap();
        pair.responder.confirm(&sas).unwrap();
        let mut a = pair.initiator.into_session().unwrap();
        let mut b = pair.responder.into_session().unwrap();
        let sealed = a.seal(b"hello").unwrap();
        assert_eq!(b.open(&sealed).unwrap(), b"hello");
        assert!(b.open(&sealed).is_err());
    }

    #[test]
    fn mismatched_sas_fails_and_yields_no_peer() {
        let mut pair = started_pair();
        complete_handshake(&mut pair);

        let error = pair.responder.confirm("000000").unwrap_err();
        assert!(matches!(error, PairingFlowError::SasMismatch));
        assert_eq!(pair.responder.phase(), PairingPhase::Failed);
        assert!(pair
            .responder
            .confirm("000000")
            .is_err_and(|error| matches!(error, PairingFlowError::NotAwaitingConfirmation)));
    }

    #[test]
    fn a_replayed_qr_is_refused_before_the_handshake() {
        let initiator_identity = DeviceIdentity::generate();
        let responder_identity = DeviceIdentity::generate();
        let qr = qr_for(&initiator_identity);
        let mut cache = ReplayCache::new();
        PairingFlow::responder(&responder_identity, qr.clone(), NOW, &mut cache).unwrap();
        let error = PairingFlow::responder(&responder_identity, qr, NOW, &mut cache).unwrap_err();
        assert!(matches!(
            error,
            PairingFlowError::Replay(ReplayError::AlreadyUsed)
        ));
    }

    #[test]
    fn a_different_qr_cannot_finish_a_handshake() {
        let initiator_identity = DeviceIdentity::generate();
        let responder_identity = DeviceIdentity::generate();
        let qr = qr_for(&initiator_identity);
        let mut other = qr.clone();
        other.exp += 1;

        let mut initiator = PairingFlow::initiator(&initiator_identity, qr, NOW).unwrap();
        let mut cache = ReplayCache::new();
        let mut responder =
            PairingFlow::responder(&responder_identity, other, NOW, &mut cache).unwrap();

        let first = initiator.write().unwrap();
        // The prologue is mixed in before the first message, so the mismatch is
        // detected as soon as the responder reads it.
        assert!(responder.read(&first).is_err());
    }

    #[test]
    fn initiator_rejects_a_qr_it_did_not_generate() {
        let initiator_identity = DeviceIdentity::generate();
        let other = DeviceIdentity::generate();
        let error = PairingFlow::initiator(&initiator_identity, qr_for(&other), NOW).unwrap_err();
        assert!(matches!(error, PairingFlowError::IdentityMismatch));
    }

    #[test]
    fn messages_must_alternate() {
        let mut pair = started_pair();
        assert!(pair.initiator.write().is_ok());
        assert!(matches!(
            pair.initiator.write(),
            Err(PairingFlowError::NotAwaitingHandshake)
        ));
        assert_eq!(pair.initiator.phase(), PairingPhase::AwaitingHandshake);
    }

    #[test]
    fn reject_discards_the_sas_and_peer() {
        let mut pair = started_pair();
        complete_handshake(&mut pair);
        pair.initiator.reject();
        assert_eq!(pair.initiator.phase(), PairingPhase::Failed);
        assert!(pair.initiator.sas().is_none());
        assert!(pair.initiator.confirm("123456").is_err());
    }
}
