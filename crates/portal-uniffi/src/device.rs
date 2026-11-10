//! Device, pairing, and secure-channel objects exposed to Kotlin.
//!
//! The Android app supplies key protection through [`FfiSecretProtector`]
//! (backed by the Android Keystore). Everything else — identity persistence,
//! QR generation and parsing, replay protection, the Noise handshake, SAS
//! confirmation, and authenticated envelopes — runs in the shared Rust core.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use portal_core::envelope::SecureSession;
use portal_core::identity::DeviceIdentity;
use portal_core::keystore::{FileKeyStore, KeyStoreError, SecretProtector};
use portal_core::pairing::{LanHint, PairingHints, PairingQr, PAIRING_TTL_SECS};
use portal_core::pairing_flow::{PairingFlow, PairingPhase};
use portal_core::replay::ReplayCache;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("keystore: {detail}")]
    Keystore { detail: String },
    #[error("pairing: {detail}")]
    Pairing { detail: String },
    #[error("channel: {detail}")]
    Channel { detail: String },
    #[error("invalid state: {detail}")]
    InvalidState { detail: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for FfiError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Keystore {
            detail: error.reason,
        }
    }
}

fn pairing_err(error: impl std::fmt::Display) -> FfiError {
    FfiError::Pairing {
        detail: error.to_string(),
    }
}

/// Wraps and unwraps secrets with a platform key that never leaves the OS.
///
/// On Android this is implemented with an AES-256-GCM key in the Android
/// Keystore; `purpose` must be passed as GCM associated data.
#[uniffi::export(with_foreign)]
pub trait FfiSecretProtector: Send + Sync {
    fn protect(&self, purpose: Vec<u8>, plaintext: Vec<u8>) -> Result<Vec<u8>, FfiError>;
    fn unprotect(&self, purpose: Vec<u8>, blob: Vec<u8>) -> Result<Vec<u8>, FfiError>;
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiLanHint {
    pub ip: String,
    pub port: u16,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPairingOffer {
    /// Base64url payload to render as a QR code. Contains the pairing PSK.
    pub qr_text: String,
    pub expires_at_unix: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPeer {
    pub device_id_hex: String,
    pub static_public_hex: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPairingPhase {
    AwaitingHandshake,
    AwaitingConfirmation,
    Confirmed,
    Failed,
    Closed,
}

impl From<PairingPhase> for FfiPairingPhase {
    fn from(phase: PairingPhase) -> Self {
        match phase {
            PairingPhase::AwaitingHandshake => Self::AwaitingHandshake,
            PairingPhase::AwaitingConfirmation => Self::AwaitingConfirmation,
            PairingPhase::Confirmed => Self::Confirmed,
            PairingPhase::Failed => Self::Failed,
        }
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// This installation's identity plus the responder replay cache.
#[derive(uniffi::Object)]
pub struct PortalDevice {
    identity: DeviceIdentity,
    replay: Mutex<ReplayCache>,
}

impl PortalDevice {
    pub fn from_identity(identity: DeviceIdentity) -> Arc<Self> {
        Arc::new(Self {
            identity,
            replay: Mutex::new(ReplayCache::new()),
        })
    }
}

#[uniffi::export]
impl PortalDevice {
    /// Opens (or creates on first run) the device identity stored in
    /// `data_dir`, with the static key wrapped by `protector`.
    #[uniffi::constructor]
    pub fn open(
        data_dir: String,
        protector: Arc<dyn FfiSecretProtector>,
    ) -> Result<Arc<Self>, FfiError> {
        let store = FileKeyStore::new(data_dir, ForeignProtector(protector)).map_err(|e| {
            FfiError::Keystore {
                detail: e.to_string(),
            }
        })?;
        let identity = store
            .load_or_create_identity()
            .map_err(|e| FfiError::Keystore {
                detail: e.to_string(),
            })?;
        Ok(Self::from_identity(identity))
    }

    pub fn device_id_hex(&self) -> String {
        self.identity.dev_id().to_hex()
    }

    pub fn fingerprint(&self) -> String {
        self.identity.fingerprint()
    }

    /// Creates a fresh single-use pairing payload valid for 120 seconds.
    pub fn create_pairing_offer(
        &self,
        lan_hints: Vec<FfiLanHint>,
    ) -> Result<FfiPairingOffer, FfiError> {
        let expires_at_unix = now_unix() + PAIRING_TTL_SECS;
        let hints = PairingHints {
            lan: lan_hints
                .into_iter()
                .map(|h| LanHint {
                    ip: h.ip,
                    port: h.port,
                })
                .collect(),
            ..PairingHints::default()
        };
        let qr = PairingQr::new(
            *self.identity.dev_id().as_bytes(),
            self.identity.static_public_bytes(),
            expires_at_unix,
            hints,
        );
        Ok(FfiPairingOffer {
            qr_text: qr.to_base64url().map_err(pairing_err)?,
            expires_at_unix,
        })
    }

    /// Starts pairing as the device that displayed `qr_text`.
    pub fn start_initiator(&self, qr_text: String) -> Result<Arc<PairingSession>, FfiError> {
        let now = now_unix();
        let qr = PairingQr::from_base64url(&qr_text, now).map_err(pairing_err)?;
        let flow = PairingFlow::initiator(&self.identity, qr, now).map_err(pairing_err)?;
        Ok(PairingSession::new(flow))
    }

    /// Starts pairing as the device that scanned `qr_text`. Each payload can
    /// be used at most once per device.
    pub fn start_responder(&self, qr_text: String) -> Result<Arc<PairingSession>, FfiError> {
        let now = now_unix();
        let qr = PairingQr::from_base64url(&qr_text, now).map_err(pairing_err)?;
        let mut replay = self.replay.lock().map_err(|_| FfiError::InvalidState {
            detail: "replay cache poisoned".into(),
        })?;
        let flow =
            PairingFlow::responder(&self.identity, qr, now, &mut replay).map_err(pairing_err)?;
        Ok(PairingSession::new(flow))
    }
}

/// One pairing attempt: three handshake messages, then SAS confirmation.
#[derive(uniffi::Object)]
pub struct PairingSession {
    flow: Mutex<Option<PairingFlow>>,
}

impl PairingSession {
    fn new(flow: PairingFlow) -> Arc<Self> {
        Arc::new(Self {
            flow: Mutex::new(Some(flow)),
        })
    }

    fn with_flow<T>(
        &self,
        f: impl FnOnce(&mut PairingFlow) -> Result<T, FfiError>,
    ) -> Result<T, FfiError> {
        let mut guard = self.flow.lock().map_err(|_| FfiError::InvalidState {
            detail: "pairing session poisoned".into(),
        })?;
        let flow = guard.as_mut().ok_or_else(|| FfiError::InvalidState {
            detail: "pairing session already closed".into(),
        })?;
        f(flow)
    }
}

#[uniffi::export]
impl PairingSession {
    pub fn phase(&self) -> FfiPairingPhase {
        self.with_flow(|flow| Ok(flow.phase().into()))
            .unwrap_or(FfiPairingPhase::Closed)
    }

    /// The six-digit code to show the user once the handshake has finished.
    pub fn sas(&self) -> Option<String> {
        self.with_flow(|flow| Ok(flow.sas().map(str::to_string)))
            .ok()
            .flatten()
    }

    /// Produces this side's next handshake message to send to the peer.
    pub fn write_message(&self) -> Result<Vec<u8>, FfiError> {
        self.with_flow(|flow| flow.write().map_err(pairing_err))
    }

    /// Consumes a handshake message received from the peer.
    pub fn read_message(&self, message: Vec<u8>) -> Result<(), FfiError> {
        self.with_flow(|flow| flow.read(&message).map_err(pairing_err))
    }

    /// Confirms with the code the user read on the other device.
    pub fn confirm(&self, peer_sas: String) -> Result<FfiPeer, FfiError> {
        self.with_flow(|flow| {
            let peer = flow.confirm(&peer_sas).map_err(pairing_err)?;
            Ok(FfiPeer {
                device_id_hex: hex_encode(&peer.dev_id),
                static_public_hex: hex_encode(&peer.static_pub),
            })
        })
    }

    pub fn reject(&self) {
        let _ = self.with_flow(|flow| {
            flow.reject();
            Ok(())
        });
    }

    /// Turns a confirmed pairing into an authenticated channel. The pairing
    /// session is closed afterwards.
    pub fn open_channel(&self) -> Result<Arc<SecureChannel>, FfiError> {
        let mut guard = self.flow.lock().map_err(|_| FfiError::InvalidState {
            detail: "pairing session poisoned".into(),
        })?;
        let flow = guard.take().ok_or_else(|| FfiError::InvalidState {
            detail: "pairing session already closed".into(),
        })?;
        if flow.phase() != PairingPhase::Confirmed {
            *guard = Some(flow);
            return Err(FfiError::InvalidState {
                detail: "pairing has not been confirmed".into(),
            });
        }
        let session = flow.into_session().map_err(pairing_err)?;
        Ok(Arc::new(SecureChannel {
            session: Mutex::new(session),
        }))
    }
}

/// Authenticated, replay-protected messages over a confirmed pairing.
#[derive(uniffi::Object)]
pub struct SecureChannel {
    session: Mutex<SecureSession>,
}

impl SecureChannel {
    fn with_session<T>(
        &self,
        f: impl FnOnce(&mut SecureSession) -> Result<T, FfiError>,
    ) -> Result<T, FfiError> {
        let mut guard = self.session.lock().map_err(|_| FfiError::InvalidState {
            detail: "channel poisoned".into(),
        })?;
        f(&mut guard)
    }
}

fn channel_err(error: impl std::fmt::Display) -> FfiError {
    FfiError::Channel {
        detail: error.to_string(),
    }
}

#[uniffi::export]
impl SecureChannel {
    pub fn seal(&self, payload: Vec<u8>) -> Result<Vec<u8>, FfiError> {
        self.with_session(|s| s.seal(&payload).map_err(channel_err))
    }

    pub fn open(&self, ciphertext: Vec<u8>) -> Result<Vec<u8>, FfiError> {
        self.with_session(|s| s.open(&ciphertext).map_err(channel_err))
    }

    pub fn epoch(&self) -> u32 {
        self.with_session(|s| Ok(s.epoch())).unwrap_or(0)
    }

    pub fn rekey_required(&self) -> bool {
        self.with_session(|s| Ok(s.rekey_required()))
            .unwrap_or(true)
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stand-in for the Kotlin protector. Not secure; tests the plumbing.
    struct XorProtector;

    impl FfiSecretProtector for XorProtector {
        fn protect(&self, purpose: Vec<u8>, plaintext: Vec<u8>) -> Result<Vec<u8>, FfiError> {
            let mut out = purpose;
            out.extend(plaintext.iter().map(|b| b ^ 0x5A));
            Ok(out)
        }

        fn unprotect(&self, purpose: Vec<u8>, blob: Vec<u8>) -> Result<Vec<u8>, FfiError> {
            let body = blob
                .strip_prefix(purpose.as_slice())
                .ok_or(FfiError::Keystore {
                    detail: "purpose mismatch".into(),
                })?;
            Ok(body.iter().map(|b| b ^ 0x5A).collect())
        }
    }

    fn device(name: &str) -> (Arc<PortalDevice>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "portal-ffi-{name}-{}",
            portal_core::identity::DeviceId::generate().to_hex()
        ));
        let device =
            PortalDevice::open(dir.to_string_lossy().into_owned(), Arc::new(XorProtector)).unwrap();
        (device, dir)
    }

    #[test]
    fn device_identity_persists_across_open() {
        let (first, dir) = device("persist");
        let again =
            PortalDevice::open(dir.to_string_lossy().into_owned(), Arc::new(XorProtector)).unwrap();
        assert_eq!(first.device_id_hex(), again.device_id_hex());
        assert_eq!(first.fingerprint(), again.fingerprint());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn full_pairing_over_ffi_then_secure_messages() {
        let (windows, dir_a) = device("init");
        let (phone, dir_b) = device("resp");

        let offer = windows
            .create_pairing_offer(vec![FfiLanHint {
                ip: "192.168.1.10".into(),
                port: 47100,
            }])
            .unwrap();
        let initiator = windows.start_initiator(offer.qr_text.clone()).unwrap();
        let responder = phone.start_responder(offer.qr_text.clone()).unwrap();

        responder
            .read_message(initiator.write_message().unwrap())
            .unwrap();
        initiator
            .read_message(responder.write_message().unwrap())
            .unwrap();
        responder
            .read_message(initiator.write_message().unwrap())
            .unwrap();

        assert_eq!(initiator.phase(), FfiPairingPhase::AwaitingConfirmation);
        let sas_a = initiator.sas().unwrap();
        let sas_b = responder.sas().unwrap();
        assert_eq!(sas_a, sas_b);
        assert!(initiator.open_channel().is_err());

        let peer_of_phone = responder.confirm(sas_a.clone()).unwrap();
        let peer_of_windows = initiator.confirm(sas_b).unwrap();
        assert_eq!(peer_of_phone.device_id_hex, windows.device_id_hex());
        assert_eq!(peer_of_windows.device_id_hex, phone.device_id_hex());

        let a = initiator.open_channel().unwrap();
        let b = responder.open_channel().unwrap();
        assert_eq!(initiator.phase(), FfiPairingPhase::Closed);

        let sealed = a.seal(b"hello phone".to_vec()).unwrap();
        assert_eq!(b.open(sealed.clone()).unwrap(), b"hello phone");
        assert!(b.open(sealed).is_err(), "replay must be rejected");
        let reply = b.seal(b"hi".to_vec()).unwrap();
        assert_eq!(a.open(reply).unwrap(), b"hi");

        // The same QR cannot start a second pairing on the phone.
        assert!(phone.start_responder(offer.qr_text).is_err());

        std::fs::remove_dir_all(dir_a).unwrap();
        std::fs::remove_dir_all(dir_b).unwrap();
    }
}
