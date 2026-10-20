use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum CoreEvent {
    PairingStarted,
    PairingConfirmed {
        sas: String,
    },
    PairingFailed {
        reason: String,
    },
    PathUp {
        path: String,
    },
    PathDown {
        path: String,
    },
    TransferOffered {
        xfer_id: String,
    },
    TransferProgress {
        xfer_id: String,
        done: u64,
        total: u64,
    },
    TransferDone {
        xfer_id: String,
        verified: bool,
    },
    TransferFailed {
        xfer_id: String,
        reason: String,
    },
    ConfirmationRequired {
        xfer_id: String,
        reason: String,
    },
    PeerRevoked {
        dev_id: String,
    },
    Audit {
        event: String,
    },
}

impl CoreEvent {
    pub fn name(&self) -> &'static str {
        match self {
            Self::PairingStarted => "pairing_started",
            Self::PairingConfirmed { .. } => "pairing_confirmed",
            Self::PairingFailed { .. } => "pairing_failed",
            Self::PathUp { .. } => "path_up",
            Self::PathDown { .. } => "path_down",
            Self::TransferOffered { .. } => "transfer_offered",
            Self::TransferProgress { .. } => "transfer_progress",
            Self::TransferDone { .. } => "transfer_done",
            Self::TransferFailed { .. } => "transfer_failed",
            Self::ConfirmationRequired { .. } => "confirmation_required",
            Self::PeerRevoked { .. } => "peer_revoked",
            Self::Audit { .. } => "audit",
        }
    }
}

pub trait EventSink: Send + Sync {
    fn publish(&self, event: CoreEvent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_names_are_stable() {
        assert_eq!(CoreEvent::PairingStarted.name(), "pairing_started");
        assert_eq!(
            CoreEvent::TransferProgress {
                xfer_id: "x".into(),
                done: 1,
                total: 2
            }
            .name(),
            "transfer_progress"
        );
    }
}
