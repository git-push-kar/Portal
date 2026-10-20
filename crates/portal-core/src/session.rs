use crate::transport::PathKind;

pub const REKEY_BYTES: u64 = 1024 * 1024 * 1024;
pub const REKEY_SECONDS: u64 = 60 * 60;
pub const REPLAY_WINDOW: u64 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionLimits {
    pub bytes_since_rekey: u64,
    pub seconds_since_rekey: u64,
}

impl SessionLimits {
    pub fn new() -> Self {
        Self {
            bytes_since_rekey: 0,
            seconds_since_rekey: 0,
        }
    }

    pub fn record(&mut self, bytes: u64, seconds: u64) {
        self.bytes_since_rekey = self.bytes_since_rekey.saturating_add(bytes);
        self.seconds_since_rekey = self.seconds_since_rekey.saturating_add(seconds);
    }

    pub fn rekey_required(&self) -> bool {
        self.bytes_since_rekey >= REKEY_BYTES || self.seconds_since_rekey >= REKEY_SECONDS
    }
}

impl Default for SessionLimits {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPhase {
    Connecting,
    Authenticating,
    Active { path: PathKind },
    Reconnecting,
    Closed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rekeys_after_one_gibibyte() {
        let mut limits = SessionLimits::new();
        limits.record(REKEY_BYTES - 1, 0);
        assert!(!limits.rekey_required());
        limits.record(1, 0);
        assert!(limits.rekey_required());
    }

    #[test]
    fn rekeys_after_one_hour() {
        let mut limits = SessionLimits::new();
        limits.record(0, REKEY_SECONDS);
        assert!(limits.rekey_required());
    }
}
