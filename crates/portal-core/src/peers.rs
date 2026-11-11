//! Trusted peer records, encrypted at rest.
//!
//! A peer is added only after SAS confirmation on both sides. The whole list
//! is serialized as CBOR and wrapped by the platform [`SecretProtector`]: peer
//! identities and network hints are private metadata even though they are not
//! key material.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::keystore::{KeyStoreError, SecretProtector};
use crate::pairing::LanHint;

pub const PEERS_PURPOSE: &[u8] = b"portal/peers/v1";
const PEERS_FILE: &str = "peers.bin";
pub const MAX_PEER_NAME: usize = 64;
pub const MAX_PEERS: usize = 64;
const MAX_HINTS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPeer {
    #[serde(with = "serde_bytes")]
    pub dev_id: [u8; 16],
    #[serde(with = "serde_bytes")]
    pub static_pub: [u8; 32],
    pub name: String,
    pub paired_at: u64,
    /// Last LAN addresses the peer announced. Hints only; never trusted for
    /// authentication.
    pub lan: Vec<LanHint>,
    /// Accept files from this device without asking ("Always allow").
    /// Risky files still ask. Absent in records written before this field.
    #[serde(default)]
    pub auto_accept: bool,
}

impl StoredPeer {
    pub fn dev_id_hex(&self) -> String {
        hex::encode(self.dev_id)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PeerStoreError {
    #[error(transparent)]
    KeyStore(#[from] KeyStoreError),
    #[error("peer store I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("peer store is corrupt")]
    Corrupt,
    #[error("too many paired devices")]
    Full,
}

pub struct PeerStore {
    path: PathBuf,
    protector: Arc<dyn SecretProtector>,
    peers: Mutex<Vec<StoredPeer>>,
}

impl PeerStore {
    pub fn open(
        dir: impl Into<PathBuf>,
        protector: Arc<dyn SecretProtector>,
    ) -> Result<Self, PeerStoreError> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let path = dir.join(PEERS_FILE);
        let peers = match fs::read(&path) {
            Ok(blob) => {
                let plain = zeroize::Zeroizing::new(protector.unprotect(PEERS_PURPOSE, &blob)?);
                ciborium::from_reader(plain.as_slice()).map_err(|_| PeerStoreError::Corrupt)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            path,
            protector,
            peers: Mutex::new(peers),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<StoredPeer>> {
        self.peers.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn persist(&self, peers: &[StoredPeer]) -> Result<(), PeerStoreError> {
        let mut plain = zeroize::Zeroizing::new(Vec::new());
        ciborium::into_writer(&peers, &mut *plain).map_err(|_| PeerStoreError::Corrupt)?;
        let blob = self.protector.protect(PEERS_PURPOSE, &plain)?;
        crate::keystore::write_atomic(&self.path, &blob)?;
        Ok(())
    }

    pub fn list(&self) -> Vec<StoredPeer> {
        self.lock().clone()
    }

    pub fn get(&self, dev_id: &[u8; 16]) -> Option<StoredPeer> {
        self.lock().iter().find(|p| &p.dev_id == dev_id).cloned()
    }

    pub fn find_by_static(&self, static_pub: &[u8; 32]) -> Option<StoredPeer> {
        self.lock()
            .iter()
            .find(|p| &p.static_pub == static_pub)
            .cloned()
    }

    /// Inserts or replaces a peer (re-pairing the same device replaces it).
    pub fn upsert(&self, mut peer: StoredPeer) -> Result<(), PeerStoreError> {
        peer.name = clean_name(&peer.name);
        peer.lan.truncate(MAX_HINTS);
        let mut peers = self.lock();
        let mut next = peers.clone();
        next.retain(|p| p.dev_id != peer.dev_id);
        if next.len() >= MAX_PEERS {
            return Err(PeerStoreError::Full);
        }
        next.push(peer);
        self.persist(&next)?;
        *peers = next;
        Ok(())
    }

    pub fn update_lan(&self, dev_id: &[u8; 16], lan: Vec<LanHint>) -> Result<(), PeerStoreError> {
        let mut peers = self.lock();
        let mut next = peers.clone();
        let Some(peer) = next.iter_mut().find(|p| &p.dev_id == dev_id) else {
            return Ok(());
        };
        if peer.lan == lan {
            return Ok(());
        }
        peer.lan = lan.into_iter().take(MAX_HINTS).collect();
        self.persist(&next)?;
        *peers = next;
        Ok(())
    }

    pub fn set_auto_accept(&self, dev_id: &[u8; 16], value: bool) -> Result<bool, PeerStoreError> {
        let mut peers = self.lock();
        let mut next = peers.clone();
        let Some(peer) = next.iter_mut().find(|p| &p.dev_id == dev_id) else {
            return Ok(false);
        };
        peer.auto_accept = value;
        self.persist(&next)?;
        *peers = next;
        Ok(true)
    }

    pub fn remove(&self, dev_id: &[u8; 16]) -> Result<bool, PeerStoreError> {
        let mut peers = self.lock();
        let mut next = peers.clone();
        let before = next.len();
        next.retain(|p| &p.dev_id != dev_id);
        if next.len() == before {
            return Ok(false);
        }
        self.persist(&next)?;
        *peers = next;
        Ok(true)
    }
}

/// Peer names come from the other device: strip control characters and bound
/// the length so they are safe to display.
pub fn clean_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_PEER_NAME)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Unnamed device".into()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keystore::test_support::TestProtector;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portal-peers-{name}-{}",
            crate::identity::DeviceId::generate().to_hex()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn peer(n: u8) -> StoredPeer {
        StoredPeer {
            dev_id: [n; 16],
            static_pub: [n; 32],
            name: format!("Device {n}"),
            paired_at: 1,
            auto_accept: false,
            lan: vec![LanHint {
                ip: "10.0.0.2".into(),
                port: 47100,
            }],
        }
    }

    #[test]
    fn peers_persist_encrypted_and_reload() {
        let dir = temp_dir("persist");
        let store = PeerStore::open(&dir, Arc::new(TestProtector)).unwrap();
        store.upsert(peer(1)).unwrap();
        store.upsert(peer(2)).unwrap();
        store
            .upsert(StoredPeer {
                name: "Renamed".into(),
                ..peer(1)
            })
            .unwrap();

        let raw = fs::read(dir.join(PEERS_FILE)).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"Renamed"));

        let reopened = PeerStore::open(&dir, Arc::new(TestProtector)).unwrap();
        assert_eq!(reopened.list().len(), 2);
        assert_eq!(reopened.get(&[1; 16]).unwrap().name, "Renamed");
        assert!(reopened.find_by_static(&[2; 32]).is_some());
        assert!(!reopened.get(&[1; 16]).unwrap().auto_accept);
        assert!(reopened.set_auto_accept(&[1; 16], true).unwrap());
        assert!(
            PeerStore::open(&dir, Arc::new(TestProtector))
                .unwrap()
                .get(&[1; 16])
                .unwrap()
                .auto_accept
        );
        assert!(reopened.remove(&[2; 16]).unwrap());
        assert!(!reopened.remove(&[2; 16]).unwrap());
        assert_eq!(
            PeerStore::open(&dir, Arc::new(TestProtector))
                .unwrap()
                .list()
                .len(),
            1
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn records_without_auto_accept_still_load() {
        #[derive(serde::Serialize)]
        struct OldPeer {
            #[serde(with = "serde_bytes")]
            dev_id: [u8; 16],
            #[serde(with = "serde_bytes")]
            static_pub: [u8; 32],
            name: String,
            paired_at: u64,
            lan: Vec<LanHint>,
        }
        let mut bytes = Vec::new();
        ciborium::into_writer(
            &vec![OldPeer {
                dev_id: [3; 16],
                static_pub: [3; 32],
                name: "old".into(),
                paired_at: 1,
                lan: vec![],
            }],
            &mut bytes,
        )
        .unwrap();
        let peers: Vec<StoredPeer> = ciborium::from_reader(bytes.as_slice()).unwrap();
        assert!(!peers[0].auto_accept);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Phone\u{7}\n "), "Phone");
        assert_eq!(clean_name(""), "Unnamed device");
        assert_eq!(clean_name(&"x".repeat(500)).len(), MAX_PEER_NAME);
    }
}
