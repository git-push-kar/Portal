//! A running Portal device: listener, pairing, and transfers over LAN.
//!
//! Apps create one [`Node`] and receive everything that happens through
//! [`NodeEvents`]. All blocking network work runs on background threads; the
//! public methods either return immediately or do one short, bounded
//! operation.
//!
//! Roles:
//! - The device that shows the QR listens and is the Noise pairing initiator.
//! - The device that scans connects to a QR hint and is the responder.
//! - After pairing, either side can connect to the other (Noise IK).

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::conn::{
    finish_pairing, read_preface, run_pairing_handshake, session_initiator, session_responder,
    write_preface, ConnError, Connection, Mode,
};
use crate::engine::{self, ItemSource, ReceivedItem, TransferError};
use crate::identity::DeviceIdentity;
use crate::keystore::{FileKeyStore, SecretProtector};
use crate::pairing::{LanHint, PairingHints, PairingQr, PAIRING_TTL_SECS};
use crate::pairing_flow::PairingFlow;
use crate::peers::{clean_name, PeerStore, StoredPeer};
use crate::replay::ReplayCache;
use crate::wire::{Message, WIRE_VERSION};

pub const DEFAULT_PORT: u16 = 47100;
/// QR codes carry `portal://pair/<code>` so a phone's camera app can hand
/// them to Portal; the bare code is accepted too.
pub const PAIR_LINK_PREFIX: &str = "portal://pair/";

pub fn pairing_link(code: &str) -> String {
    format!("{PAIR_LINK_PREFIX}{code}")
}

/// Extracts the pairing code from a link or returns the trimmed input.
pub fn strip_pair_link(input: &str) -> &str {
    let trimmed = input.trim();
    trimmed
        .strip_prefix(PAIR_LINK_PREFIX)
        .unwrap_or(trimmed)
        .trim_end_matches('/')
}
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const PAIRING_IO_TIMEOUT: Duration = Duration::from_secs(PAIRING_TTL_SECS + 30);
const SESSION_IO_TIMEOUT: Duration = Duration::from_secs(60);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(PAIRING_TTL_SECS);
/// How long an incoming file request waits for the user.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(110);

#[derive(Debug, Clone)]
pub struct NodeConfig {
    /// Identity and peer store location (app-private).
    pub data_dir: PathBuf,
    /// Where received files are placed.
    pub download_dir: PathBuf,
    pub device_name: String,
    /// 0 picks a free port.
    pub listen_port: u16,
    pub bind_addr: IpAddr,
    /// Addresses to advertise in QR codes and hellos. Empty: auto-detect.
    pub advertise: Vec<IpAddr>,
    /// Optional relay (`host:port`) used when no LAN path works.
    pub relay: Option<String>,
    /// UDP address for LAN discovery beacons; None disables discovery.
    pub discovery_bind: Option<SocketAddr>,
    /// Where beacons are sent; None means broadcast on the discovery port.
    pub discovery_targets: Option<Vec<SocketAddr>>,
}

impl NodeConfig {
    pub fn new(data_dir: PathBuf, download_dir: PathBuf, device_name: &str) -> Self {
        Self {
            data_dir,
            download_dir,
            device_name: device_name.to_string(),
            listen_port: DEFAULT_PORT,
            bind_addr: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            advertise: Vec::new(),
            relay: None,
            discovery_bind: Some(SocketAddr::from((
                [0, 0, 0, 0],
                crate::discovery::DEFAULT_PORT,
            ))),
            discovery_targets: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfo {
    pub dev_id_hex: String,
    pub name: String,
    pub fingerprint: String,
    pub auto_accept: bool,
}

/// One item in an incoming request, for the "Allow?" prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferSummary {
    pub name: String,
    pub size: u64,
    pub risky: bool,
}

/// The user's answer to a [`NodeEvent::TransferRequest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub accept: bool,
    /// Also accept future transfers from this device without asking.
    pub always: bool,
}

impl From<&StoredPeer> for PeerInfo {
    fn from(peer: &StoredPeer) -> Self {
        Self {
            dev_id_hex: peer.dev_id_hex(),
            name: peer.name.clone(),
            fingerprint: fingerprint(&peer.static_pub),
            auto_accept: peer.auto_accept,
        }
    }
}

pub fn fingerprint(static_pub: &[u8; 32]) -> String {
    blake3::hash(static_pub).to_hex().chars().take(16).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum NodeEvent {
    /// Show this code and ask the user whether it matches the other device.
    PairingCode {
        pairing_id: u64,
        sas: String,
    },
    Paired {
        pairing_id: u64,
        peer: PeerInfo,
    },
    PairingFailed {
        pairing_id: u64,
        reason: String,
    },
    TextReceived {
        peer: PeerInfo,
        text: String,
    },
    /// A paired device wants to send files. Answer with
    /// [`Node::respond_transfer`]; unanswered requests are declined after
    /// [`REQUEST_TIMEOUT`].
    TransferRequest {
        transfer_id: u64,
        peer: PeerInfo,
        items: Vec<OfferSummary>,
        total_bytes: u64,
    },
    UrlReceived {
        peer: PeerInfo,
        url: String,
    },
    TransferStarted {
        transfer_id: u64,
        peer: PeerInfo,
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
        peer: PeerInfo,
        incoming: bool,
        items: Vec<ReceivedItem>,
    },
    TransferFailed {
        transfer_id: u64,
        reason: String,
    },
}

pub trait NodeEvents: Send + Sync {
    fn on_event(&self, event: NodeEvent);
}

#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    #[error("storage: {0}")]
    Storage(String),
    #[error("network: {0}")]
    Network(String),
    #[error("pairing: {0}")]
    Pairing(String),
    #[error("unknown peer")]
    UnknownPeer,
    #[error("peer unreachable")]
    Unreachable,
    #[error("transfer: {0}")]
    Transfer(String),
}

impl From<ConnError> for NodeError {
    fn from(e: ConnError) -> Self {
        Self::Network(e.to_string())
    }
}

struct Inner {
    config: NodeConfig,
    identity: DeviceIdentity,
    peers: PeerStore,
    replay: Mutex<ReplayCache>,
    events: Arc<dyn NodeEvents>,
    pending_offer: Mutex<Option<PairingQr>>,
    confirmations: Mutex<HashMap<u64, mpsc::Sender<bool>>>,
    requests: Mutex<HashMap<u64, mpsc::Sender<Decision>>>,
    next_id: AtomicU64,
    port: u16,
    shutdown: AtomicBool,
    /// Bumped whenever the peer list changes, so the relay registration
    /// can be refreshed.
    peers_generation: AtomicU64,
    relay_control: Mutex<Option<TcpStream>>,
    discovery: Option<UdpSocket>,
}

pub struct Node {
    inner: Arc<Inner>,
    listener: Option<thread::JoinHandle<()>>,
    discovery: Option<thread::JoinHandle<()>>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Best-effort primary LAN address: the source address the OS would use for
/// an outbound route. No packet is sent.
pub fn detect_lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

impl Node {
    pub fn start(
        config: NodeConfig,
        protector: Arc<dyn SecretProtector>,
        events: Arc<dyn NodeEvents>,
    ) -> Result<Self, NodeError> {
        let keystore = FileKeyStore::new(&config.data_dir, protector.clone())
            .map_err(|e| NodeError::Storage(e.to_string()))?;
        let identity = keystore
            .load_or_create_identity()
            .map_err(|e| NodeError::Storage(e.to_string()))?;
        let peers = PeerStore::open(&config.data_dir, protector)
            .map_err(|e| NodeError::Storage(e.to_string()))?;
        std::fs::create_dir_all(&config.download_dir)
            .map_err(|e| NodeError::Storage(e.to_string()))?;

        let listener = TcpListener::bind(SocketAddr::new(config.bind_addr, config.listen_port))
            .or_else(|_| TcpListener::bind(SocketAddr::new(config.bind_addr, 0)))
            .map_err(|e| NodeError::Network(e.to_string()))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| NodeError::Network(e.to_string()))?;
        let port = listener
            .local_addr()
            .map_err(|e| NodeError::Network(e.to_string()))?
            .port();

        // Discovery is best effort: if the port is taken, run without it.
        let discovery = config
            .discovery_bind
            .and_then(|addr| crate::discovery::bind(addr).ok());
        let inner = Arc::new(Inner {
            config,
            identity,
            peers,
            replay: Mutex::new(ReplayCache::new()),
            events,
            pending_offer: Mutex::new(None),
            confirmations: Mutex::new(HashMap::new()),
            requests: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            port,
            shutdown: AtomicBool::new(false),
            peers_generation: AtomicU64::new(0),
            relay_control: Mutex::new(None),
            discovery,
        });
        let discovery_thread = if inner.discovery.is_some() {
            let discovery_inner = inner.clone();
            Some(
                thread::Builder::new()
                    .name("portal-discovery".into())
                    .spawn(move || discovery_loop(discovery_inner))
                    .map_err(|e| NodeError::Network(e.to_string()))?,
            )
        } else {
            None
        };
        if inner.config.relay.is_some() {
            let relay_inner = inner.clone();
            thread::Builder::new()
                .name("portal-relay".into())
                .spawn(move || relay_loop(relay_inner))
                .map_err(|e| NodeError::Network(e.to_string()))?;
        }
        let accept_inner = inner.clone();
        let handle = thread::Builder::new()
            .name("portal-listener".into())
            .spawn(move || accept_loop(accept_inner, listener))
            .map_err(|e| NodeError::Network(e.to_string()))?;
        Ok(Self {
            inner,
            listener: Some(handle),
            discovery: discovery_thread,
        })
    }

    pub fn port(&self) -> u16 {
        self.inner.port
    }

    pub fn device_id_hex(&self) -> String {
        self.inner.identity.dev_id().to_hex()
    }

    pub fn fingerprint(&self) -> String {
        self.inner.identity.fingerprint()
    }

    pub fn device_name(&self) -> String {
        self.inner.config.device_name.clone()
    }

    pub fn peers(&self) -> Vec<PeerInfo> {
        self.inner.peers.list().iter().map(PeerInfo::from).collect()
    }

    pub fn forget_peer(&self, dev_id_hex: &str) -> Result<bool, NodeError> {
        let dev_id = parse_dev_id(dev_id_hex)?;
        let removed = self
            .inner
            .peers
            .remove(&dev_id)
            .map_err(|e| NodeError::Storage(e.to_string()))?;
        self.inner.peers_generation.fetch_add(1, Ordering::SeqCst);
        Ok(removed)
    }

    /// Creates a single-use QR payload pointing at this node's listener.
    /// Replaces any earlier unused offer.
    pub fn create_pairing_offer(&self) -> Result<(String, u64), NodeError> {
        let expires = now_unix() + PAIRING_TTL_SECS;
        let qr = PairingQr::new(
            *self.inner.identity.dev_id().as_bytes(),
            self.inner.identity.static_public_bytes(),
            expires,
            PairingHints {
                lan: self.inner.lan_hints(),
                ..PairingHints::default()
            },
        );
        let text = qr
            .to_base64url()
            .map_err(|e| NodeError::Pairing(e.to_string()))?;
        *lock(&self.inner.pending_offer) = Some(qr);
        Ok((text, expires))
    }

    pub fn cancel_pairing_offer(&self) {
        lock(&self.inner.pending_offer).take();
    }

    /// Starts pairing with a scanned QR. Returns the pairing ID used in
    /// subsequent [`NodeEvent::PairingCode`] / `Paired` / `PairingFailed`.
    pub fn pair_with_qr(&self, qr_text: &str) -> Result<u64, NodeError> {
        let now = now_unix();
        let qr = PairingQr::from_base64url(strip_pair_link(qr_text), now)
            .map_err(|e| NodeError::Pairing(e.to_string()))?;
        if qr.hints.lan.is_empty() {
            return Err(NodeError::Pairing("the code has no network address".into()));
        }
        let flow = {
            let mut replay = lock(&self.inner.replay);
            PairingFlow::responder(&self.inner.identity, qr.clone(), now, &mut replay)
                .map_err(|e| NodeError::Pairing(e.to_string()))?
        };
        let pairing_id = self.inner.next_id();
        let inner = self.inner.clone();
        thread::spawn(move || {
            let result = (|| -> Result<PeerInfo, NodeError> {
                let mut stream = connect_any(&qr.hints.lan).ok_or(NodeError::Unreachable)?;
                stream.set_read_timeout(Some(PAIRING_IO_TIMEOUT)).ok();
                write_preface(&mut stream, Mode::Pairing)?;
                inner.complete_pairing(stream, flow, pairing_id, false)
            })();
            inner.report_pairing(pairing_id, result);
        });
        Ok(pairing_id)
    }

    /// The user's answer to a [`NodeEvent::PairingCode`].
    pub fn confirm_pairing(&self, pairing_id: u64, accept: bool) -> bool {
        match lock(&self.inner.confirmations).remove(&pairing_id) {
            Some(tx) => tx.send(accept).is_ok(),
            None => false,
        }
    }

    /// The user's answer to a [`NodeEvent::TransferRequest`].
    pub fn respond_transfer(&self, transfer_id: u64, decision: Decision) -> bool {
        match lock(&self.inner.requests).remove(&transfer_id) {
            Some(tx) => tx.send(decision).is_ok(),
            None => false,
        }
    }

    /// Turns "Always allow" on or off for a device.
    pub fn set_auto_accept(&self, dev_id_hex: &str, value: bool) -> Result<bool, NodeError> {
        self.inner
            .peers
            .set_auto_accept(&parse_dev_id(dev_id_hex)?, value)
            .map_err(|e| NodeError::Storage(e.to_string()))
    }

    pub fn send_text(&self, dev_id_hex: &str, text: &str) -> Result<(), NodeError> {
        let message = if is_single_url(text) {
            Message::Url {
                id: self.inner.next_id(),
                url: text.trim().to_string(),
            }
        } else {
            Message::Text {
                id: self.inner.next_id(),
                text: text.to_string(),
            }
        };
        message
            .validate()
            .map_err(|e| NodeError::Transfer(e.to_string()))?;
        let peer = self.inner.peer(dev_id_hex)?;
        let mut conn = self.inner.connect(&peer)?;
        conn.send(&message)?;
        match conn.recv()? {
            Message::Ack { .. } => {}
            _ => return Err(NodeError::Network("no acknowledgement".into())),
        }
        let _ = conn.send(&Message::Close);
        Ok(())
    }

    /// Sends files/folders in the background. Progress and the result arrive
    /// as events with the returned transfer ID.
    pub fn send_paths(&self, dev_id_hex: &str, paths: Vec<PathBuf>) -> Result<u64, NodeError> {
        let sources =
            engine::sources_from_paths(&paths).map_err(|e| NodeError::Transfer(e.to_string()))?;
        self.send_sources(dev_id_hex, sources)
    }

    pub fn send_sources(
        &self,
        dev_id_hex: &str,
        sources: Vec<Box<dyn ItemSource>>,
    ) -> Result<u64, NodeError> {
        if sources.is_empty() {
            return Err(NodeError::Transfer("nothing to send".into()));
        }
        let peer = self.inner.peer(dev_id_hex)?;
        let transfer_id = self.inner.next_id();
        let inner = self.inner.clone();
        thread::spawn(move || {
            let info = PeerInfo::from(&peer);
            let result = (|| -> Result<(), NodeError> {
                let mut conn = inner.connect(&peer)?;
                // The receiver may ask its user first.
                conn.stream()
                    .set_read_timeout(Some(REQUEST_TIMEOUT + Duration::from_secs(20)))
                    .ok();
                inner.events.on_event(NodeEvent::TransferStarted {
                    transfer_id,
                    peer: info.clone(),
                    incoming: false,
                    items: sources.len() as u32,
                    total_bytes: sources.iter().map(|s| s.size()).sum(),
                });
                let events = inner.events.clone();
                let mut progress = throttled(move |done, total| {
                    events.on_event(NodeEvent::TransferProgress {
                        transfer_id,
                        done,
                        total,
                    })
                });
                engine::send_items(&mut conn, transfer_id, &sources, &mut progress)
                    .map_err(|e| NodeError::Transfer(e.to_string()))?;
                let _ = conn.send(&Message::Close);
                Ok(())
            })();
            inner.events.on_event(match result {
                Ok(()) => NodeEvent::TransferCompleted {
                    transfer_id,
                    peer: info,
                    incoming: false,
                    items: Vec::new(),
                },
                Err(e) => NodeEvent::TransferFailed {
                    transfer_id,
                    reason: e.to_string(),
                },
            });
        });
        Ok(transfer_id)
    }

    pub fn shutdown(&mut self) {
        self.inner.shutdown.store(true, Ordering::SeqCst);
        if let Some(control) = lock(&self.inner.relay_control).take() {
            let _ = control.shutdown(std::net::Shutdown::Both);
        }
        if let Some(handle) = self.listener.take() {
            let _ = handle.join();
        }
        // Wait so the discovery port is free for a restarted node.
        if let Some(handle) = self.discovery.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn parse_dev_id(hex_id: &str) -> Result<[u8; 16], NodeError> {
    hex::decode(hex_id)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or(NodeError::UnknownPeer)
}

fn is_single_url(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with("https://") || t.starts_with("http://"))
        && !t.chars().any(char::is_whitespace)
        && t.len() <= 8 * 1024
}

/// Emits at most ~10 progress updates per second, plus the final one.
fn throttled(mut f: impl FnMut(u64, u64)) -> impl FnMut(u64, u64) {
    let mut last = std::time::Instant::now() - Duration::from_secs(1);
    move |done, total| {
        if done == total || last.elapsed() >= Duration::from_millis(100) {
            last = std::time::Instant::now();
            f(done, total);
        }
    }
}

fn connect_any(hints: &[LanHint]) -> Option<TcpStream> {
    hints.iter().find_map(|hint| {
        let ip: IpAddr = hint.ip.parse().ok()?;
        let stream =
            TcpStream::connect_timeout(&SocketAddr::new(ip, hint.port), CONNECT_TIMEOUT).ok()?;
        stream.set_nodelay(true).ok();
        Some(stream)
    })
}

/// Beacons every 15 s, records where paired devices are, and answers queries.
fn discovery_loop(inner: Arc<Inner>) {
    const INTERVAL: Duration = Duration::from_secs(15);
    let Some(socket) = inner.discovery.as_ref() else {
        return;
    };
    let mut last = std::time::Instant::now() - INTERVAL;
    let mut buf = [0u8; 2048];
    while !inner.shutdown.load(Ordering::SeqCst) {
        if last.elapsed() >= INTERVAL {
            inner.broadcast_beacon(false);
            last = std::time::Instant::now();
        }
        let Ok((len, from)) = socket.recv_from(&mut buf) else {
            continue;
        };
        let Some(beacon) = crate::discovery::Beacon::decode(&buf[..len]) else {
            continue;
        };
        let peers = inner.peers.list();
        let Some(peer) = beacon.sender(&inner.identity, &peers, now_unix()) else {
            continue;
        };
        let found = LanHint {
            ip: from.ip().to_string(),
            port: beacon.port,
        };
        if peer.lan.first() != Some(&found) {
            let mut lan = vec![found];
            lan.extend(
                peer.lan
                    .iter()
                    .filter(|h| h.ip != from.ip().to_string())
                    .cloned(),
            );
            let _ = inner.peers.update_lan(&peer.dev_id, lan);
        }
        if beacon.query {
            let _ = socket.send_to(&inner.beacon(false), from);
        }
    }
}

/// Keeps a registration on the relay for all paired peers and accepts knocks.
/// Re-registers when peers change, when mailbox IDs rotate, or on errors.
fn relay_loop(inner: Arc<Inner>) {
    const REFRESH: Duration = Duration::from_secs(20 * 60);
    let relay = inner.config.relay.clone().unwrap_or_default();
    let mut backoff = Duration::from_secs(1);
    while !inner.shutdown.load(Ordering::SeqCst) {
        let peers = inner.peers.list();
        if peers.is_empty() {
            thread::sleep(Duration::from_millis(500));
            continue;
        }
        let generation = inner.peers_generation.load(Ordering::SeqCst);
        let mailboxes = crate::relay::listen_mailboxes(&inner.identity, &peers, now_unix());
        let mut listening = match crate::relay::Listening::open(&relay, &mailboxes, CONNECT_TIMEOUT)
        {
            Ok(l) => l,
            Err(_) => {
                thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(60));
                continue;
            }
        };
        backoff = Duration::from_secs(1);
        *lock(&inner.relay_control) = listening.try_clone_stream().ok();
        // Short read timeout so peer-list changes are noticed promptly.
        listening.set_poll_interval(Duration::from_secs(2));
        let registered = std::time::Instant::now();
        loop {
            if inner.shutdown.load(Ordering::SeqCst)
                || inner.peers_generation.load(Ordering::SeqCst) != generation
                || registered.elapsed() > REFRESH
            {
                break;
            }
            match listening.next_event() {
                Ok(Some((_, ticket))) => {
                    let inner = inner.clone();
                    let relay = relay.clone();
                    thread::spawn(move || {
                        if let Ok(stream) =
                            crate::relay::accept_via(&relay, &ticket, CONNECT_TIMEOUT)
                        {
                            inner.handle_incoming(stream, None);
                        }
                    });
                }
                Ok(None) => {}
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::TimedOut =>
                {
                    if listening.silent_for() > Duration::from_secs(90) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        listening.shutdown();
        lock(&inner.relay_control).take();
    }
}

fn accept_loop(inner: Arc<Inner>, listener: TcpListener) {
    while !inner.shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, addr)) => {
                let inner = inner.clone();
                thread::spawn(move || {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_nodelay(true);
                    inner.handle_incoming(stream, Some(addr));
                });
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => thread::sleep(Duration::from_millis(200)),
        }
    }
}

impl Inner {
    fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }

    fn lan_hints(&self) -> Vec<LanHint> {
        let ips: Vec<IpAddr> = if self.config.advertise.is_empty() {
            detect_lan_ip().into_iter().collect()
        } else {
            self.config.advertise.clone()
        };
        ips.into_iter()
            .map(|ip| LanHint {
                ip: ip.to_string(),
                port: self.port,
            })
            .collect()
    }

    fn hello(&self) -> Message {
        Message::Hello {
            v: WIRE_VERSION,
            name: crate::wire::truncate_utf8(&self.config.device_name, crate::wire::MAX_NAME_LEN),
            lan: self.lan_hints(),
        }
    }

    fn peer(&self, dev_id_hex: &str) -> Result<StoredPeer, NodeError> {
        self.peers
            .get(&parse_dev_id(dev_id_hex)?)
            .ok_or(NodeError::UnknownPeer)
    }

    /// Records where a peer can be reached: what it announced, plus the
    /// address it actually connected from (with its announced port).
    fn learn_hints(&self, dev_id: &[u8; 16], announced: &[LanHint], seen_ip: Option<IpAddr>) {
        let mut hints: Vec<LanHint> = Vec::new();
        if let (Some(ip), Some(port)) = (seen_ip, announced.first().map(|h| h.port)) {
            hints.push(LanHint {
                ip: ip.to_string(),
                port,
            });
        }
        for hint in announced {
            if !hints.contains(hint) {
                hints.push(hint.clone());
            }
        }
        if !hints.is_empty() {
            let _ = self.peers.update_lan(dev_id, hints);
        }
    }

    fn exchange_hello<S: io::Read + io::Write>(
        &self,
        conn: &mut Connection<S>,
        we_speak_first: bool,
        seen_ip: Option<IpAddr>,
    ) -> Result<(), NodeError> {
        if we_speak_first {
            conn.send(&self.hello())?;
        }
        match conn.recv()? {
            Message::Hello { v, lan, .. } if v == WIRE_VERSION => {
                self.learn_hints(&conn.peer().dev_id, &lan, seen_ip);
            }
            Message::Hello { v, .. } => {
                return Err(NodeError::Network(format!(
                    "unsupported protocol version {v}"
                )))
            }
            _ => return Err(NodeError::Network("expected hello".into())),
        }
        if !we_speak_first {
            conn.send(&self.hello())?;
        }
        Ok(())
    }

    fn connect(&self, peer: &StoredPeer) -> Result<Connection<TcpStream>, NodeError> {
        let own = self.lan_hints();
        let hints: Vec<LanHint> = peer
            .lan
            .iter()
            .filter(|h| !own.contains(h))
            .cloned()
            .collect();
        // Stored hints first; if all are stale, ask the LAN where the peer is
        // now; then the relay.
        let lan = connect_any(&hints).or_else(|| {
            let fresh = self.rediscover(peer)?;
            connect_any(&fresh)
        });
        let (mut stream, seen) = match lan {
            Some(stream) => {
                let seen = stream.peer_addr().ok().map(|a| a.ip());
                (stream, seen)
            }
            None => (self.connect_relay(peer)?, None),
        };
        stream.set_read_timeout(Some(SESSION_IO_TIMEOUT)).ok();
        write_preface(&mut stream, Mode::Session)?;
        let mut conn = session_initiator(stream, &self.identity, peer)?;
        self.exchange_hello(&mut conn, true, seen)?;
        Ok(conn)
    }

    fn beacon(&self, query: bool) -> Vec<u8> {
        crate::discovery::Beacon::ours(
            &self.identity,
            &self.peers.list(),
            self.port,
            query,
            now_unix(),
        )
        .encode()
    }

    fn beacon_targets(&self) -> Vec<SocketAddr> {
        self.config.discovery_targets.clone().unwrap_or_else(|| {
            let port = self
                .config
                .discovery_bind
                .map(|a| a.port())
                .unwrap_or(crate::discovery::DEFAULT_PORT);
            crate::discovery::default_targets(port, detect_lan_ip())
        })
    }

    fn broadcast_beacon(&self, query: bool) {
        let Some(socket) = &self.discovery else {
            return;
        };
        if self.peers.list().is_empty() {
            return;
        }
        let packet = self.beacon(query);
        for target in self.beacon_targets() {
            let _ = socket.send_to(&packet, target);
        }
    }

    /// Asks paired devices on the LAN to announce themselves and waits up to
    /// 1.5 s for this peer's address to change. Returns the new hints.
    fn rediscover(&self, peer: &StoredPeer) -> Option<Vec<LanHint>> {
        self.discovery.as_ref()?;
        let before = self
            .peers
            .get(&peer.dev_id)
            .map(|p| p.lan)
            .unwrap_or_default();
        self.broadcast_beacon(true);
        let deadline = std::time::Instant::now() + Duration::from_millis(1500);
        while std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
            if let Some(now) = self.peers.get(&peer.dev_id) {
                if now.lan != before {
                    let own = self.lan_hints();
                    return Some(now.lan.into_iter().filter(|h| !own.contains(h)).collect());
                }
            }
        }
        None
    }

    /// Reaches a peer through the relay, if one is configured.
    fn connect_relay(&self, peer: &StoredPeer) -> Result<TcpStream, NodeError> {
        let relay = self.config.relay.as_deref().ok_or(NodeError::Unreachable)?;
        let mailbox = crate::relay::connect_mailbox(&self.identity, peer, now_unix());
        crate::relay::connect_via(relay, &mailbox, CONNECT_TIMEOUT).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => NodeError::Unreachable,
            _ => NodeError::Network(format!("relay: {e}")),
        })
    }

    /// Shared by both pairing roles after the transport is connected.
    fn complete_pairing(
        &self,
        mut stream: TcpStream,
        mut flow: PairingFlow,
        pairing_id: u64,
        displayed_qr: bool,
    ) -> Result<PeerInfo, NodeError> {
        let seen = stream.peer_addr().ok().map(|a| a.ip());
        run_pairing_handshake(&mut stream, &mut flow).map_err(|e| match e {
            ConnError::Closed => NodeError::Pairing(
                "the other device is not waiting for this code; show a new code and try again"
                    .into(),
            ),
            other => other.into(),
        })?;
        let sas = flow
            .sas()
            .ok_or_else(|| NodeError::Pairing("no code".into()))?
            .to_string();

        let (tx, rx) = mpsc::channel();
        lock(&self.confirmations).insert(pairing_id, tx);
        self.events.on_event(NodeEvent::PairingCode {
            pairing_id,
            sas: sas.clone(),
        });
        let accepted = rx.recv_timeout(CONFIRM_TIMEOUT).unwrap_or(false);
        lock(&self.confirmations).remove(&pairing_id);
        if !accepted {
            flow.reject();
            return Err(NodeError::Pairing("the code was not confirmed".into()));
        }
        flow.confirm(&sas)
            .map_err(|e| NodeError::Pairing(e.to_string()))?;
        let (mut conn, name) =
            finish_pairing(stream, flow, &self.config.device_name).map_err(|e| match e {
                ConnError::Closed => NodeError::Pairing("the other device did not confirm".into()),
                other => NodeError::Pairing(other.to_string()),
            })?;

        let peer = StoredPeer {
            dev_id: conn.peer().dev_id,
            static_pub: conn.peer().static_pub,
            name: clean_name(&name),
            paired_at: now_unix(),
            auto_accept: false,
            lan: Vec::new(),
        };
        self.peers
            .upsert(peer.clone())
            .map_err(|e| NodeError::Storage(e.to_string()))?;
        self.peers_generation.fetch_add(1, Ordering::SeqCst);
        // Learn the peer's listener so either side can start later sessions.
        // The QR displayer speaks first.
        self.exchange_hello(&mut conn, displayed_qr, seen)?;
        let stored = self.peers.get(&peer.dev_id).unwrap_or(peer);
        Ok(PeerInfo::from(&stored))
    }

    fn report_pairing(&self, pairing_id: u64, result: Result<PeerInfo, NodeError>) {
        self.events.on_event(match result {
            Ok(peer) => NodeEvent::Paired { pairing_id, peer },
            Err(e) => NodeEvent::PairingFailed {
                pairing_id,
                reason: e.to_string(),
            },
        });
    }

    fn handle_incoming(self: &Arc<Self>, mut stream: TcpStream, addr: Option<SocketAddr>) {
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let Ok(mode) = read_preface(&mut stream) else {
            return;
        };
        match mode {
            Mode::Pairing => {
                // Pairing requires the QR's LAN path; never over the relay.
                if addr.is_none() {
                    return;
                }
                let Some(qr) = lock(&self.pending_offer).take() else {
                    return;
                };
                stream.set_read_timeout(Some(PAIRING_IO_TIMEOUT)).ok();
                let pairing_id = self.next_id();
                let result = PairingFlow::initiator(&self.identity, qr, now_unix())
                    .map_err(|e| NodeError::Pairing(e.to_string()))
                    .and_then(|flow| self.complete_pairing(stream, flow, pairing_id, true));
                self.report_pairing(pairing_id, result);
            }
            Mode::Session => {
                stream.set_read_timeout(Some(SESSION_IO_TIMEOUT)).ok();
                let Ok(mut conn) =
                    session_responder(stream, &self.identity, |key| self.peers.find_by_static(key))
                else {
                    return;
                };
                if self
                    .exchange_hello(&mut conn, false, addr.map(|a| a.ip()))
                    .is_err()
                {
                    return;
                }
                self.serve_session(conn);
            }
        }
    }

    fn serve_session(&self, mut conn: Connection<TcpStream>) {
        let Some(peer) = self.peers.get(&conn.peer().dev_id) else {
            return;
        };
        let info = PeerInfo::from(&peer);
        loop {
            let message = match conn.recv() {
                Ok(m) => m,
                Err(_) => return,
            };
            match message {
                Message::Text { id, text } => {
                    self.events.on_event(NodeEvent::TextReceived {
                        peer: info.clone(),
                        text,
                    });
                    if conn.send(&Message::Ack { id }).is_err() {
                        return;
                    }
                }
                Message::Url { id, url } => {
                    self.events.on_event(NodeEvent::UrlReceived {
                        peer: info.clone(),
                        url,
                    });
                    if conn.send(&Message::Ack { id }).is_err() {
                        return;
                    }
                }
                Message::Offer { id, items } => {
                    if !self.receive_offer(&mut conn, &info, id, items) {
                        return;
                    }
                }
                Message::Ping => {
                    if conn.send(&Message::Pong).is_err() {
                        return;
                    }
                }
                Message::Close => return,
                _ => return,
            }
        }
    }

    /// Raises a TransferRequest and waits for the user's decision.
    fn ask(&self, transfer_id: u64, info: &PeerInfo, items: &[crate::wire::OfferItem]) -> Decision {
        let (tx, rx) = mpsc::channel();
        lock(&self.requests).insert(transfer_id, tx);
        self.events.on_event(NodeEvent::TransferRequest {
            transfer_id,
            peer: info.clone(),
            items: items
                .iter()
                .map(|i| OfferSummary {
                    name: i.name.clone(),
                    size: i.size,
                    risky: crate::handlers::is_risky_name(&i.name),
                })
                .collect(),
            total_bytes: items.iter().map(|i| i.size).sum(),
        });
        let decision = rx.recv_timeout(REQUEST_TIMEOUT).unwrap_or(Decision {
            accept: false,
            always: false,
        });
        lock(&self.requests).remove(&transfer_id);
        decision
    }

    fn receive_offer(
        &self,
        conn: &mut Connection<TcpStream>,
        info: &PeerInfo,
        remote_id: u64,
        items: Vec<crate::wire::OfferItem>,
    ) -> bool {
        let transfer_id = self.next_id();
        let risky = items
            .iter()
            .any(|i| crate::handlers::is_risky_name(&i.name));
        let auto = self
            .peers
            .get(&conn.peer().dev_id)
            .is_some_and(|p| p.auto_accept);
        if !auto || risky {
            let decision = self.ask(transfer_id, info, &items);
            if !decision.accept {
                let _ = engine::decline(conn, remote_id, "declined");
                self.events.on_event(NodeEvent::TransferFailed {
                    transfer_id,
                    reason: "Declined".into(),
                });
                return true;
            }
            if decision.always {
                let _ = self.peers.set_auto_accept(&conn.peer().dev_id, true);
            }
        }
        self.events.on_event(NodeEvent::TransferStarted {
            transfer_id,
            peer: info.clone(),
            incoming: true,
            items: items.len() as u32,
            total_bytes: items.iter().map(|i| i.size).sum(),
        });
        let events = self.events.clone();
        let mut progress = throttled(move |done, total| {
            events.on_event(NodeEvent::TransferProgress {
                transfer_id,
                done,
                total,
            })
        });
        let result = engine::receive_items(
            conn,
            remote_id,
            &items,
            &self.config.download_dir,
            &mut progress,
        );
        let keep_going = matches!(
            result,
            Ok(_) | Err(TransferError::InvalidName(_)) | Err(TransferError::Integrity(_))
        );
        self.events.on_event(match result {
            Ok(received) => NodeEvent::TransferCompleted {
                transfer_id,
                peer: info.clone(),
                incoming: true,
                items: received,
            },
            Err(e) => NodeEvent::TransferFailed {
                transfer_id,
                reason: e.to_string(),
            },
        });
        keep_going
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_links_round_trip() {
        assert_eq!(strip_pair_link(&pairing_link("abc_-9")), "abc_-9");
        assert_eq!(strip_pair_link("  abc  "), "abc");
        assert_eq!(strip_pair_link("portal://pair/abc/"), "abc");
    }
}
