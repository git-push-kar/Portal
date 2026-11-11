//! Kotlin surface for a running Portal node (LAN pairing and transfers).

use std::io::{self, Read};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use portal_core::engine::{ItemSource, ReceivedItem};
use portal_core::keystore::{KeyStoreError, SecretProtector};
use portal_core::node::{
    Decision, Node, NodeConfig, NodeEvent, NodeEvents, OfferSummary, PeerInfo,
};

use crate::device::{FfiError, FfiPairingOffer, FfiSecretProtector};

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPeerInfo {
    pub device_id_hex: String,
    pub name: String,
    pub fingerprint: String,
    /// "Always allow" files from this device.
    pub auto_accept: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiOfferItem {
    pub name: String,
    pub size: u64,
    pub risky: bool,
}

impl From<OfferSummary> for FfiOfferItem {
    fn from(o: OfferSummary) -> Self {
        Self {
            name: o.name,
            size: o.size,
            risky: o.risky,
        }
    }
}

impl From<PeerInfo> for FfiPeerInfo {
    fn from(p: PeerInfo) -> Self {
        Self {
            device_id_hex: p.dev_id_hex,
            name: p.name,
            fingerprint: p.fingerprint,
            auto_accept: p.auto_accept,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiReceivedItem {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub risky: bool,
}

impl From<ReceivedItem> for FfiReceivedItem {
    fn from(item: ReceivedItem) -> Self {
        Self {
            path: item.path.to_string_lossy().into_owned(),
            name: item.name,
            size: item.size,
            risky: item.risky,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum FfiNodeEvent {
    PairingCode {
        pairing_id: u64,
        sas: String,
    },
    Paired {
        pairing_id: u64,
        peer: FfiPeerInfo,
    },
    PairingFailed {
        pairing_id: u64,
        reason: String,
    },
    TextReceived {
        peer: FfiPeerInfo,
        text: String,
    },
    /// Ask the user, then call `respond_transfer`.
    TransferRequest {
        transfer_id: u64,
        peer: FfiPeerInfo,
        items: Vec<FfiOfferItem>,
        total_bytes: u64,
    },
    UrlReceived {
        peer: FfiPeerInfo,
        url: String,
    },
    TransferStarted {
        transfer_id: u64,
        peer: FfiPeerInfo,
        incoming: bool,
        items: u32,
        total_bytes: u64,
    },
    TransferProgress {
        transfer_id: u64,
        done: u64,
        total: u64,
    },
    TransferCompleted {
        transfer_id: u64,
        peer: FfiPeerInfo,
        incoming: bool,
        items: Vec<FfiReceivedItem>,
    },
    TransferFailed {
        transfer_id: u64,
        reason: String,
    },
}

impl From<NodeEvent> for FfiNodeEvent {
    fn from(event: NodeEvent) -> Self {
        match event {
            NodeEvent::PairingCode { pairing_id, sas } => Self::PairingCode { pairing_id, sas },
            NodeEvent::Paired { pairing_id, peer } => Self::Paired {
                pairing_id,
                peer: peer.into(),
            },
            NodeEvent::PairingFailed { pairing_id, reason } => {
                Self::PairingFailed { pairing_id, reason }
            }
            NodeEvent::TextReceived { peer, text } => Self::TextReceived {
                peer: peer.into(),
                text,
            },
            NodeEvent::TransferRequest {
                transfer_id,
                peer,
                items,
                total_bytes,
            } => Self::TransferRequest {
                transfer_id,
                peer: peer.into(),
                items: items.into_iter().map(Into::into).collect(),
                total_bytes,
            },
            NodeEvent::UrlReceived { peer, url } => Self::UrlReceived {
                peer: peer.into(),
                url,
            },
            NodeEvent::TransferStarted {
                transfer_id,
                peer,
                incoming,
                items,
                total_bytes,
            } => Self::TransferStarted {
                transfer_id,
                peer: peer.into(),
                incoming,
                items,
                total_bytes,
            },
            NodeEvent::TransferProgress {
                transfer_id,
                done,
                total,
            } => Self::TransferProgress {
                transfer_id,
                done,
                total,
            },
            NodeEvent::TransferCompleted {
                transfer_id,
                peer,
                incoming,
                items,
            } => Self::TransferCompleted {
                transfer_id,
                peer: peer.into(),
                incoming,
                items: items.into_iter().map(Into::into).collect(),
            },
            NodeEvent::TransferFailed {
                transfer_id,
                reason,
            } => Self::TransferFailed {
                transfer_id,
                reason,
            },
        }
    }
}

/// Receives node events on a background thread. Implementations must hop to
/// the UI thread themselves and must not block.
#[uniffi::export(with_foreign)]
pub trait FfiNodeListener: Send + Sync {
    fn on_event(&self, event: FfiNodeEvent);
}

/// A readable stream supplied by the app (e.g. a content URI on Android).
#[uniffi::export(with_foreign)]
pub trait FfiReader: Send + Sync {
    /// Returns up to `max` bytes; an empty result means end of stream.
    fn read(&self, max: u32) -> Result<Vec<u8>, FfiError>;
    /// Releases the stream. (Not `close`: that collides with Kotlin's
    /// `AutoCloseable.close` on the generated class.)
    fn release(&self);
}

/// One item to send that is not a plain filesystem path.
///
/// Implementations must not throw from `name`/`mime`: an exception from a
/// non-`Result` callback is fatal in UniFFI. Anything that touches I/O
/// (`size`, `open`) returns a `Result`.
#[uniffi::export(with_foreign)]
pub trait FfiItemSource: Send + Sync {
    fn name(&self) -> String;
    fn size(&self) -> Result<u64, FfiError>;
    fn mime(&self) -> Option<String>;
    /// Opens a fresh stream from the beginning. Called twice per transfer:
    /// once to fingerprint, once to send.
    fn open(&self) -> Result<Arc<dyn FfiReader>, FfiError>;
}

struct ForeignListener(Arc<dyn FfiNodeListener>);

impl NodeEvents for ForeignListener {
    fn on_event(&self, event: NodeEvent) {
        self.0.on_event(event.into());
    }
}

struct ForeignProtector(Arc<dyn FfiSecretProtector>);

impl SecretProtector for ForeignProtector {
    fn protect(&self, purpose: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        self.0
            .protect(purpose.to_vec(), plaintext.to_vec())
            .map_err(|e| KeyStoreError::Protect(e.to_string()))
    }

    fn unprotect(&self, purpose: &[u8], blob: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        self.0
            .unprotect(purpose.to_vec(), blob.to_vec())
            .map_err(|e| KeyStoreError::Unprotect(e.to_string()))
    }
}

/// A foreign item with its metadata resolved up front, so failures surface
/// to the caller before any network work and the core sees plain values.
struct ForeignSource {
    inner: Arc<dyn FfiItemSource>,
    name: String,
    size: u64,
    mime: Option<String>,
}

impl ForeignSource {
    fn resolve(inner: Arc<dyn FfiItemSource>) -> Result<Self, FfiError> {
        let name = inner.name();
        let size = inner.size().map_err(|e| FfiError::Channel {
            detail: format!("{name}: {e}"),
        })?;
        let mime = inner.mime();
        Ok(Self {
            inner,
            name,
            size,
            mime,
        })
    }
}

struct ForeignRead(Arc<dyn FfiReader>);

impl Read for ForeignRead {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let max = buf.len().min(256 * 1024) as u32;
        let bytes = self
            .0
            .read(max)
            .map_err(|e| io::Error::other(e.to_string()))?;
        if bytes.len() > buf.len() {
            return Err(io::Error::other("reader returned more than requested"));
        }
        buf[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}

impl Drop for ForeignRead {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl ItemSource for ForeignSource {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn size(&self) -> u64 {
        self.size
    }

    fn mime(&self) -> Option<String> {
        self.mime.clone()
    }

    fn open(&self) -> io::Result<Box<dyn Read + Send>> {
        let reader = self
            .inner
            .open()
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Box::new(ForeignRead(reader)))
    }
}

fn node_err(e: impl std::fmt::Display) -> FfiError {
    FfiError::Channel {
        detail: e.to_string(),
    }
}

#[derive(uniffi::Record)]
pub struct FfiNodeConfig {
    pub data_dir: String,
    pub download_dir: String,
    pub device_name: String,
    /// 0 picks a free port; the apps use 47100.
    pub listen_port: u16,
    /// Addresses to advertise; empty auto-detects the primary LAN address.
    pub advertise: Vec<String>,
    /// Optional relay `host:port`, used when no LAN path works.
    pub relay: Option<String>,
}

#[derive(uniffi::Object)]
pub struct PortalNode {
    node: Mutex<Option<Node>>,
}

impl PortalNode {
    fn with<T>(&self, f: impl FnOnce(&Node) -> Result<T, FfiError>) -> Result<T, FfiError> {
        let guard = self.node.lock().map_err(|_| FfiError::InvalidState {
            detail: "node poisoned".into(),
        })?;
        let node = guard.as_ref().ok_or_else(|| FfiError::InvalidState {
            detail: "node stopped".into(),
        })?;
        f(node)
    }
}

#[uniffi::export]
impl PortalNode {
    #[uniffi::constructor]
    pub fn start(
        config: FfiNodeConfig,
        protector: Arc<dyn FfiSecretProtector>,
        listener: Arc<dyn FfiNodeListener>,
    ) -> Result<Arc<Self>, FfiError> {
        let mut core = NodeConfig::new(
            PathBuf::from(config.data_dir),
            PathBuf::from(config.download_dir),
            &config.device_name,
        );
        core.listen_port = config.listen_port;
        core.advertise = config
            .advertise
            .iter()
            .filter_map(|ip| ip.parse::<IpAddr>().ok())
            .collect();
        core.relay = config.relay.filter(|r| !r.trim().is_empty());
        let node = Node::start(
            core,
            Arc::new(ForeignProtector(protector)),
            Arc::new(ForeignListener(listener)),
        )
        .map_err(|e| FfiError::Keystore {
            detail: e.to_string(),
        })?;
        Ok(Arc::new(Self {
            node: Mutex::new(Some(node)),
        }))
    }

    pub fn port(&self) -> u16 {
        self.with(|n| Ok(n.port())).unwrap_or(0)
    }

    pub fn device_id_hex(&self) -> String {
        self.with(|n| Ok(n.device_id_hex())).unwrap_or_default()
    }

    pub fn fingerprint(&self) -> String {
        self.with(|n| Ok(n.fingerprint())).unwrap_or_default()
    }

    pub fn peers(&self) -> Vec<FfiPeerInfo> {
        self.with(|n| Ok(n.peers().into_iter().map(Into::into).collect()))
            .unwrap_or_default()
    }

    pub fn forget_peer(&self, device_id_hex: String) -> Result<bool, FfiError> {
        self.with(|n| n.forget_peer(&device_id_hex).map_err(node_err))
    }

    pub fn create_pairing_offer(&self) -> Result<FfiPairingOffer, FfiError> {
        self.with(|n| {
            let (qr_text, expires_at_unix) = n.create_pairing_offer().map_err(node_err)?;
            Ok(FfiPairingOffer {
                qr_text,
                expires_at_unix,
            })
        })
    }

    pub fn cancel_pairing_offer(&self) {
        let _ = self.with(|n| {
            n.cancel_pairing_offer();
            Ok(())
        });
    }

    pub fn pair_with_qr(&self, qr_text: String) -> Result<u64, FfiError> {
        self.with(|n| {
            n.pair_with_qr(&qr_text).map_err(|e| FfiError::Pairing {
                detail: e.to_string(),
            })
        })
    }

    /// Answers a TransferRequest. `always` also allows future files from
    /// this device without asking (risky files still ask).
    pub fn respond_transfer(&self, transfer_id: u64, accept: bool, always: bool) -> bool {
        self.with(|n| Ok(n.respond_transfer(transfer_id, Decision { accept, always })))
            .unwrap_or(false)
    }

    pub fn set_auto_accept(&self, device_id_hex: String, value: bool) -> Result<bool, FfiError> {
        self.with(|n| n.set_auto_accept(&device_id_hex, value).map_err(node_err))
    }

    pub fn confirm_pairing(&self, pairing_id: u64, accept: bool) -> bool {
        self.with(|n| Ok(n.confirm_pairing(pairing_id, accept)))
            .unwrap_or(false)
    }

    /// Blocking network call; call from a background dispatcher.
    pub fn send_text(&self, device_id_hex: String, text: String) -> Result<(), FfiError> {
        self.with(|n| n.send_text(&device_id_hex, &text).map_err(node_err))
    }

    pub fn send_paths(&self, device_id_hex: String, paths: Vec<String>) -> Result<u64, FfiError> {
        self.with(|n| {
            n.send_paths(
                &device_id_hex,
                paths.into_iter().map(PathBuf::from).collect(),
            )
            .map_err(node_err)
        })
    }

    pub fn send_items(
        &self,
        device_id_hex: String,
        items: Vec<Arc<dyn FfiItemSource>>,
    ) -> Result<u64, FfiError> {
        let sources = items
            .into_iter()
            .map(|s| ForeignSource::resolve(s).map(|s| Box::new(s) as Box<dyn ItemSource>))
            .collect::<Result<Vec<_>, _>>()?;
        self.with(|n| n.send_sources(&device_id_hex, sources).map_err(node_err))
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.node.lock() {
            if let Some(mut node) = guard.take() {
                node.shutdown();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::time::Duration;

    struct Xor;
    impl FfiSecretProtector for Xor {
        fn protect(&self, purpose: Vec<u8>, plaintext: Vec<u8>) -> Result<Vec<u8>, FfiError> {
            let mut out = purpose;
            out.extend(plaintext.iter().map(|b| b ^ 0x11));
            Ok(out)
        }
        fn unprotect(&self, purpose: Vec<u8>, blob: Vec<u8>) -> Result<Vec<u8>, FfiError> {
            Ok(blob[purpose.len()..].iter().map(|b| b ^ 0x11).collect())
        }
    }

    struct Events(Mutex<Sender<FfiNodeEvent>>);
    impl FfiNodeListener for Events {
        fn on_event(&self, event: FfiNodeEvent) {
            let _ = self.0.lock().unwrap().send(event);
        }
    }

    /// Simulates an Android content URI: bytes served in small reads.
    struct MemSource(Vec<u8>);
    struct MemReader(Mutex<io::Cursor<Vec<u8>>>);
    impl FfiReader for MemReader {
        fn read(&self, max: u32) -> Result<Vec<u8>, FfiError> {
            let mut buf = vec![0u8; (max as usize).min(1000)];
            let n = self.0.lock().unwrap().read(&mut buf).unwrap();
            buf.truncate(n);
            Ok(buf)
        }
        fn release(&self) {}
    }
    impl FfiItemSource for MemSource {
        fn name(&self) -> String {
            "IMG_0001.jpg".into()
        }
        fn size(&self) -> Result<u64, FfiError> {
            Ok(self.0.len() as u64)
        }
        fn mime(&self) -> Option<String> {
            Some("image/jpeg".into())
        }
        fn open(&self) -> Result<Arc<dyn FfiReader>, FfiError> {
            Ok(Arc::new(MemReader(Mutex::new(io::Cursor::new(
                self.0.clone(),
            )))))
        }
    }

    fn start(name: &str) -> (Arc<PortalNode>, Receiver<FfiNodeEvent>, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "portal-ffi-node-{name}-{}",
            portal_core::identity::DeviceId::generate().to_hex()
        ));
        let (tx, rx) = channel();
        let node = PortalNode::start(
            FfiNodeConfig {
                data_dir: root.join("data").to_string_lossy().into(),
                download_dir: root.join("dl").to_string_lossy().into(),
                device_name: name.into(),
                listen_port: 0,
                advertise: vec!["127.0.0.1".into()],
                relay: None,
            },
            Arc::new(Xor),
            Arc::new(Events(Mutex::new(tx))),
        )
        .unwrap();
        (node, rx, root)
    }

    fn wait<T>(rx: &Receiver<FfiNodeEvent>, mut f: impl FnMut(FfiNodeEvent) -> Option<T>) -> T {
        loop {
            if let Some(v) = f(rx.recv_timeout(Duration::from_secs(20)).unwrap()) {
                return v;
            }
        }
    }

    #[test]
    fn pair_and_send_a_streamed_item_over_ffi() {
        let (windows, wrx, wroot) = start("Windows");
        let (phone, prx, proot) = start("Phone");

        let offer = windows.create_pairing_offer().unwrap();
        let pid = phone.pair_with_qr(offer.qr_text).unwrap();
        let (wid, _) = wait(&wrx, |e| match e {
            FfiNodeEvent::PairingCode { pairing_id, sas } => Some((pairing_id, sas)),
            _ => None,
        });
        wait(&prx, |e| {
            matches!(e, FfiNodeEvent::PairingCode { .. }).then_some(())
        });
        assert!(windows.confirm_pairing(wid, true));
        assert!(phone.confirm_pairing(pid, true));
        let laptop = wait(&prx, |e| match e {
            FfiNodeEvent::Paired { peer, .. } => Some(peer),
            _ => None,
        });
        wait(&wrx, |e| {
            matches!(e, FfiNodeEvent::Paired { .. }).then_some(())
        });

        let photo: Vec<u8> = (0..150_000u32).map(|i| (i * 7 % 256) as u8).collect();
        phone
            .send_items(
                laptop.device_id_hex.clone(),
                vec![Arc::new(MemSource(photo.clone()))],
            )
            .unwrap();
        let request = wait(&wrx, |e| match e {
            FfiNodeEvent::TransferRequest {
                transfer_id, items, ..
            } => Some((transfer_id, items)),
            _ => None,
        });
        assert_eq!(request.1[0].name, "IMG_0001.jpg");
        assert!(windows.respond_transfer(request.0, true, false));
        let items = wait(&wrx, |e| match e {
            FfiNodeEvent::TransferCompleted {
                incoming: true,
                items,
                ..
            } => Some(items),
            FfiNodeEvent::TransferFailed { reason, .. } => panic!("{reason}"),
            _ => None,
        });
        assert_eq!(items[0].name, "IMG_0001.jpg");
        assert_eq!(std::fs::read(&items[0].path).unwrap(), photo);

        windows.shutdown();
        phone.shutdown();
        assert!(windows.create_pairing_offer().is_err());

        // A source whose size cannot be read fails cleanly, not fatally.
        struct Unreadable;
        impl FfiItemSource for Unreadable {
            fn name(&self) -> String {
                "denied.jpg".into()
            }
            fn size(&self) -> Result<u64, FfiError> {
                Err(FfiError::Channel {
                    detail: "no access".into(),
                })
            }
            fn mime(&self) -> Option<String> {
                None
            }
            fn open(&self) -> Result<Arc<dyn FfiReader>, FfiError> {
                Err(FfiError::Channel {
                    detail: "no access".into(),
                })
            }
        }
        let err = phone
            .send_items(laptop.device_id_hex, vec![Arc::new(Unreadable)])
            .unwrap_err();
        assert!(err.to_string().contains("denied.jpg"), "{err}");
        let _ = std::fs::remove_dir_all(wroot);
        let _ = std::fs::remove_dir_all(proot);
    }
}
