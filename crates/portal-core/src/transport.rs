use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub const BLE_FILE_LIMIT: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathKind {
    Lan,
    Hotspot,
    WifiDirect,
    WebRtc,
    Relay,
    BleSide,
}

impl PathKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lan => "lan",
            Self::Hotspot => "hotspot",
            Self::WifiDirect => "wfd",
            Self::WebRtc => "webrtc",
            Self::Relay => "relay",
            Self::BleSide => "ble",
        }
    }

    pub fn priority(self) -> u8 {
        match self {
            Self::Lan => 0,
            Self::Hotspot => 1,
            Self::WifiDirect => 2,
            Self::WebRtc => 3,
            Self::Relay => 4,
            Self::BleSide => 5,
        }
    }

    pub fn file_capable(self, size: u64) -> bool {
        self != Self::BleSide || size <= BLE_FILE_LIMIT
    }
}

impl std::str::FromStr for PathKind {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "lan" => Ok(Self::Lan),
            "hotspot" => Ok(Self::Hotspot),
            "wfd" => Ok(Self::WifiDirect),
            "webrtc" => Ok(Self::WebRtc),
            "relay" => Ok(Self::Relay),
            "ble" => Ok(Self::BleSide),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PathQuality {
    pub rtt_ms: u32,
    pub est_mbps: f32,
    pub metered: bool,
    pub reliable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub kind: PathKind,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRecord {
    pub dev_id: [u8; 16],
    pub static_pub: [u8; 32],
}

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("path unavailable")]
    Unavailable,
    #[error("authentication failed")]
    Authentication,
    #[error("transport I/O failure: {0}")]
    Io(String),
}

#[async_trait]
pub trait ByteStream: Send + Sync {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransportError>;
    async fn write_all(&mut self, buf: &[u8]) -> Result<(), TransportError>;
    async fn close(&mut self) -> Result<(), TransportError>;
}

#[async_trait]
pub trait Listener: Send + Sync {
    async fn accept(&mut self) -> Result<Box<dyn ByteStream>, TransportError>;
}

#[async_trait]
pub trait Transport: Send + Sync {
    fn kind(&self) -> PathKind;
    async fn discover(&self, peer: &PeerRecord) -> Result<Vec<Endpoint>, TransportError>;
    async fn connect(&self, ep: &Endpoint) -> Result<Box<dyn ByteStream>, TransportError>;
    async fn listen(&self) -> Result<Box<dyn Listener>, TransportError>;
    fn quality(&self) -> PathQuality;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_matches_specified_order() {
        let ordered = [
            PathKind::Lan,
            PathKind::Hotspot,
            PathKind::WifiDirect,
            PathKind::WebRtc,
            PathKind::Relay,
            PathKind::BleSide,
        ];
        for pair in ordered.windows(2) {
            assert!(pair[0].priority() < pair[1].priority());
        }
    }

    #[test]
    fn ble_is_limited_to_small_payloads() {
        assert!(PathKind::BleSide.file_capable(BLE_FILE_LIMIT));
        assert!(!PathKind::BleSide.file_capable(BLE_FILE_LIMIT + 1));
        assert!(PathKind::Lan.file_capable(u64::MAX));
    }

    #[test]
    fn path_kind_round_trips_through_str() {
        for kind in [
            PathKind::Lan,
            PathKind::Hotspot,
            PathKind::WifiDirect,
            PathKind::WebRtc,
            PathKind::Relay,
            PathKind::BleSide,
        ] {
            assert_eq!(kind.as_str().parse::<PathKind>(), Ok(kind));
        }
    }
}
