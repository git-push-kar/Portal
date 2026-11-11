//! LAN discovery between paired devices, without revealing identities.
//!
//! Devices broadcast small UDP beacons. A beacon never contains a device ID
//! or key; it carries one tag per paired peer:
//!
//! ```text
//! beacon = "PRTB" || v1 || flags(1) || port(u16 BE) || count(u8) || count * tag(16)
//! tag    = BLAKE3-keyed(derive_key("portal lan beacon v1", X25519(a, B)),
//!                       sender_dev_id || period)[..16]       period = 10 min
//! ```
//!
//! Only the two devices of a pair can compute their tags, tags rotate every
//! ten minutes, and the same device produces unrelated tags for different
//! peers, so other machines on the network learn nothing they can link.
//! A receiver that recognizes a tag learns the sender's current address
//! (source IP + announced port). Flag `QUERY` asks peers to answer at once.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

use crate::identity::DeviceIdentity;
use crate::peers::StoredPeer;

pub const MAGIC: &[u8; 4] = b"PRTB";
pub const VERSION: u8 = 1;
pub const DEFAULT_PORT: u16 = 47101;
pub const TAG_LEN: usize = 16;
pub const PERIOD_SECS: u64 = 600;
pub const FLAG_QUERY: u8 = 1;
const MAX_TAGS: usize = 64;

pub type Tag = [u8; TAG_LEN];

pub fn period_at(unix: u64) -> u64 {
    unix / PERIOD_SECS
}

/// The tag `sender` uses toward one peer in `period`.
pub fn tag(shared_secret: &[u8; 32], sender_dev_id: &[u8; 16], period: u64) -> Tag {
    let key = blake3::derive_key("portal lan beacon v1", shared_secret);
    let mut input = [0u8; 24];
    input[..16].copy_from_slice(sender_dev_id);
    input[16..].copy_from_slice(&period.to_be_bytes());
    let hash = blake3::keyed_hash(&key, &input);
    let mut out = [0u8; TAG_LEN];
    out.copy_from_slice(&hash.as_bytes()[..TAG_LEN]);
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beacon {
    pub query: bool,
    pub port: u16,
    pub tags: Vec<Tag>,
}

impl Beacon {
    /// Our beacon: one tag per peer for the current period.
    pub fn ours(
        identity: &DeviceIdentity,
        peers: &[StoredPeer],
        port: u16,
        query: bool,
        now: u64,
    ) -> Self {
        let period = period_at(now);
        let me = identity.dev_id();
        let tags = peers
            .iter()
            .take(MAX_TAGS)
            .map(|p| {
                tag(
                    &identity.shared_secret(&p.static_pub),
                    me.as_bytes(),
                    period,
                )
            })
            .collect();
        Self { query, port, tags }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(9 + self.tags.len() * TAG_LEN);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.push(if self.query { FLAG_QUERY } else { 0 });
        out.extend_from_slice(&self.port.to_be_bytes());
        out.push(self.tags.len().min(MAX_TAGS) as u8);
        for t in self.tags.iter().take(MAX_TAGS) {
            out.extend_from_slice(t);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 9 || &bytes[..4] != MAGIC || bytes[4] != VERSION {
            return None;
        }
        let query = bytes[5] & FLAG_QUERY != 0;
        let port = u16::from_be_bytes([bytes[6], bytes[7]]);
        let count = bytes[8] as usize;
        if count > MAX_TAGS || bytes.len() != 9 + count * TAG_LEN || port == 0 {
            return None;
        }
        let tags = bytes[9..].as_chunks::<TAG_LEN>().0.to_vec();
        Some(Self { query, port, tags })
    }

    /// Which of our peers sent this beacon (current or previous period, to
    /// absorb clock skew).
    pub fn sender<'a>(
        &self,
        identity: &DeviceIdentity,
        peers: &'a [StoredPeer],
        now: u64,
    ) -> Option<&'a StoredPeer> {
        let period = period_at(now);
        peers.iter().find(|peer| {
            let secret = identity.shared_secret(&peer.static_pub);
            [period, period.saturating_sub(1), period + 1]
                .iter()
                .any(|&p| self.tags.contains(&tag(&secret, &peer.dev_id, p)))
        })
    }
}

/// Where beacons go: limited broadcast plus each interface's subnet
/// broadcast when known. Tests override this.
pub fn default_targets(port: u16, lan_ip: Option<IpAddr>) -> Vec<SocketAddr> {
    let mut out = vec![SocketAddr::from(([255, 255, 255, 255], port))];
    if let Some(IpAddr::V4(ip)) = lan_ip {
        // Assume a /24 for the directed broadcast; the limited broadcast above
        // covers other masks.
        let o = ip.octets();
        out.push(SocketAddr::from(([o[0], o[1], o[2], 255], port)));
    }
    out
}

pub fn bind(addr: SocketAddr) -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind(addr)?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(500)))?;
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(identity: &DeviceIdentity) -> StoredPeer {
        StoredPeer {
            dev_id: *identity.dev_id().as_bytes(),
            static_pub: identity.static_public_bytes(),
            name: "x".into(),
            paired_at: 0,
            auto_accept: false,
            lan: vec![],
        }
    }

    #[test]
    fn peers_recognize_each_other_and_strangers_do_not() {
        let laptop = DeviceIdentity::generate();
        let phone = DeviceIdentity::generate();
        let stranger = DeviceIdentity::generate();
        let now = 1_800_000_000;

        let beacon = Beacon::ours(&phone, &[stored(&laptop)], 47100, false, now);
        let wire = Beacon::decode(&beacon.encode()).unwrap();
        assert_eq!(wire, beacon);

        let laptop_peers = [stored(&phone)];
        assert_eq!(
            wire.sender(&laptop, &laptop_peers, now).unwrap().dev_id,
            laptop_peers[0].dev_id
        );
        // Ten minutes of clock skew is fine.
        assert!(wire
            .sender(&laptop, &laptop_peers, now + PERIOD_SECS)
            .is_some());
        // Someone who paired with neither cannot attribute it.
        assert!(wire.sender(&stranger, &[stored(&phone)], now).is_none());
    }

    #[test]
    fn tags_rotate_and_differ_per_peer() {
        let me = DeviceIdentity::generate();
        let a = DeviceIdentity::generate();
        let b = DeviceIdentity::generate();
        let now = 1_800_000_000;
        let t1 = Beacon::ours(&me, &[stored(&a), stored(&b)], 1, false, now);
        assert_ne!(t1.tags[0], t1.tags[1]);
        let t2 = Beacon::ours(&me, &[stored(&a)], 1, false, now + 2 * PERIOD_SECS);
        assert_ne!(t1.tags[0], t2.tags[0]);
    }

    #[test]
    fn malformed_beacons_are_rejected() {
        assert!(Beacon::decode(b"PRTB").is_none());
        assert!(Beacon::decode(b"XXXX\x01\x00\x00\x01\x00").is_none());
        let mut b = Beacon {
            query: false,
            port: 9,
            tags: vec![[1; 16]],
        }
        .encode();
        b.pop();
        assert!(Beacon::decode(&b).is_none());
    }
}
