//! Single-use enforcement for pairing payloads.
//!
//! A scanned QR is a bearer secret. Even with a 120-second expiry, the same
//! payload can be replayed within that window, so a responder must record that
//! it has already started a pairing from a given payload and refuse a second
//! attempt. Entries live a little longer than the QR itself so a payload cannot
//! be reused during the overlap between expiry and clock skew.
//!
//! The cache is deliberately fail-closed: if it is full and nothing has
//! expired, new pairings are refused instead of evicting a live entry.

use std::collections::HashMap;

pub const REPLAY_TTL_SECS: u64 = 300;
pub const REPLAY_CAPACITY: usize = 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ReplayError {
    #[error("pairing payload was already used")]
    AlreadyUsed,
    #[error("pairing replay cache is full")]
    CapacityExhausted,
}

pub struct ReplayCache {
    ttl: u64,
    capacity: usize,
    entries: HashMap<[u8; 32], u64>,
}

impl ReplayCache {
    pub fn new() -> Self {
        Self::with_limits(REPLAY_TTL_SECS, REPLAY_CAPACITY)
    }

    pub fn with_limits(ttl: u64, capacity: usize) -> Self {
        Self {
            ttl,
            capacity,
            entries: HashMap::new(),
        }
    }

    /// Marks a pairing payload as used, or reports why it cannot be used.
    pub fn consume(&mut self, id: [u8; 32], now: u64) -> Result<(), ReplayError> {
        self.expire(now);
        if self.entries.contains_key(&id) {
            return Err(ReplayError::AlreadyUsed);
        }
        if self.entries.len() >= self.capacity {
            return Err(ReplayError::CapacityExhausted);
        }
        self.entries.insert(id, now.saturating_add(self.ttl));
        Ok(())
    }

    pub fn expire(&mut self, now: u64) {
        self.entries.retain(|_, expires_at| *expires_at > now);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for ReplayCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_payload_is_accepted_only_once() {
        let mut cache = ReplayCache::new();
        let id = [7u8; 32];
        assert_eq!(cache.consume(id, 1_000), Ok(()));
        assert_eq!(cache.consume(id, 1_001), Err(ReplayError::AlreadyUsed));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn distinct_payloads_are_independent() {
        let mut cache = ReplayCache::new();
        assert_eq!(cache.consume([1u8; 32], 1_000), Ok(()));
        assert_eq!(cache.consume([2u8; 32], 1_000), Ok(()));
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn entries_expire_after_the_ttl() {
        let mut cache = ReplayCache::with_limits(10, 4);
        assert_eq!(cache.consume([1u8; 32], 100), Ok(()));
        cache.expire(109);
        assert_eq!(cache.len(), 1);
        cache.expire(110);
        assert!(cache.is_empty());
        assert_eq!(cache.consume([1u8; 32], 110), Ok(()));
    }

    #[test]
    fn a_full_cache_refuses_new_pairings_instead_of_evicting() {
        let mut cache = ReplayCache::with_limits(10, 2);
        assert_eq!(cache.consume([1u8; 32], 100), Ok(()));
        assert_eq!(cache.consume([2u8; 32], 100), Ok(()));
        assert_eq!(
            cache.consume([3u8; 32], 100),
            Err(ReplayError::CapacityExhausted)
        );
        assert_eq!(cache.len(), 2);
        cache.expire(110);
        assert_eq!(cache.consume([3u8; 32], 110), Ok(()));
    }
}
