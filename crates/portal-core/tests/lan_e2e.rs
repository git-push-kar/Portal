//! Two full nodes on loopback: pair, exchange text/links/files, restart,
//! reconnect from persisted state.

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use portal_core::keystore::{KeyStoreError, SecretProtector};
use portal_core::node::{Decision, Node, NodeConfig, NodeEvent, NodeEvents};

struct XorProtector;

impl SecretProtector for XorProtector {
    fn protect(&self, purpose: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        let mut out = purpose.to_vec();
        out.extend(plaintext.iter().map(|b| b ^ 0x3C));
        Ok(out)
    }

    fn unprotect(&self, purpose: &[u8], blob: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        let body = blob
            .strip_prefix(purpose)
            .ok_or_else(|| KeyStoreError::Unprotect("purpose".into()))?;
        Ok(body.iter().map(|b| b ^ 0x3C).collect())
    }
}

struct Channel(Mutex<Sender<NodeEvent>>);

impl NodeEvents for Channel {
    fn on_event(&self, event: NodeEvent) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

struct TestNode {
    node: Node,
    events: Receiver<NodeEvent>,
    root: PathBuf,
}

impl TestNode {
    fn start(root: &Path, name: &str) -> Self {
        let (tx, rx) = channel();
        let mut config = NodeConfig::new(root.join("data"), root.join("downloads"), name);
        config.listen_port = 0;
        config.bind_addr = IpAddr::V4(Ipv4Addr::LOCALHOST);
        config.advertise = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
        config.discovery_bind = None;
        let node = Node::start(
            config,
            Arc::new(XorProtector),
            Arc::new(Channel(Mutex::new(tx))),
        )
        .unwrap();
        Self {
            node,
            events: rx,
            root: root.to_path_buf(),
        }
    }

    /// Waits for the first event matching `pick`, skipping progress noise.
    fn wait<T>(&self, mut pick: impl FnMut(NodeEvent) -> Option<T>) -> T {
        loop {
            let event = self
                .events
                .recv_timeout(Duration::from_secs(20))
                .expect("timed out waiting for event");
            if let Some(found) = pick(event) {
                return found;
            }
        }
    }

    fn downloads(&self) -> PathBuf {
        self.root.join("downloads")
    }
}

fn temp_root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "portal-e2e-{name}-{}",
        portal_core::identity::DeviceId::generate().to_hex()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pair(laptop: &TestNode, phone: &TestNode) -> (String, String) {
    let (qr, _) = laptop.node.create_pairing_offer().unwrap();
    let phone_pairing = phone.node.pair_with_qr(&qr).unwrap();

    let (laptop_pairing, laptop_sas) = laptop.wait(|e| match e {
        NodeEvent::PairingCode { pairing_id, sas } => Some((pairing_id, sas)),
        _ => None,
    });
    let phone_sas = phone.wait(|e| match e {
        NodeEvent::PairingCode { pairing_id, sas } if pairing_id == phone_pairing => Some(sas),
        _ => None,
    });
    assert_eq!(
        laptop_sas, phone_sas,
        "both screens must show the same code"
    );

    assert!(laptop.node.confirm_pairing(laptop_pairing, true));
    assert!(phone.node.confirm_pairing(phone_pairing, true));

    let laptop_sees = laptop.wait(|e| match e {
        NodeEvent::Paired { peer, .. } => Some(peer),
        NodeEvent::PairingFailed { reason, .. } => panic!("laptop pairing failed: {reason}"),
        _ => None,
    });
    let phone_sees = phone.wait(|e| match e {
        NodeEvent::Paired { peer, .. } => Some(peer),
        NodeEvent::PairingFailed { reason, .. } => panic!("phone pairing failed: {reason}"),
        _ => None,
    });
    assert_eq!(laptop_sees.name, "Phone");
    assert_eq!(phone_sees.name, "Laptop");
    assert_eq!(laptop_sees.dev_id_hex, phone.node.device_id_hex());
    assert_eq!(phone_sees.fingerprint, laptop.node.fingerprint());
    (laptop_sees.dev_id_hex, phone_sees.dev_id_hex)
}

#[test]
fn pair_send_restart_and_reconnect() {
    let laptop_root = temp_root("laptop");
    let phone_root = temp_root("phone");
    let laptop = TestNode::start(&laptop_root, "Laptop");
    let phone = TestNode::start(&phone_root, "Phone");

    let (phone_id, laptop_id) = pair(&laptop, &phone);

    // A QR is single use: scanning it again fails.
    let (qr, _) = laptop.node.create_pairing_offer().unwrap();
    laptop.node.cancel_pairing_offer();
    let retry = phone.node.pair_with_qr(&qr).unwrap();
    phone.wait(|e| match e {
        NodeEvent::PairingFailed { pairing_id, .. } if pairing_id == retry => Some(()),
        _ => None,
    });
    assert!(
        phone.node.pair_with_qr(&qr).is_err(),
        "replayed QR accepted"
    );

    // Text and links, both directions.
    phone.node.send_text(&laptop_id, "hello laptop").unwrap();
    assert_eq!(
        laptop.wait(|e| match e {
            NodeEvent::TextReceived { text, peer } => Some((text, peer.name)),
            _ => None,
        }),
        ("hello laptop".to_string(), "Phone".to_string())
    );
    laptop
        .node
        .send_text(&phone_id, "https://example.com/a?b=c")
        .unwrap();
    assert_eq!(
        phone.wait(|e| match e {
            NodeEvent::UrlReceived { url, .. } => Some(url),
            _ => None,
        }),
        "https://example.com/a?b=c"
    );

    // A folder from the laptop to the phone.
    let folder = laptop_root.join("Album");
    std::fs::create_dir_all(folder.join("raw")).unwrap();
    let photo: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(folder.join("raw/img.jpg"), &photo).unwrap();
    std::fs::write(folder.join("caption.txt"), b"sunset").unwrap();
    let transfer = laptop
        .node
        .send_paths(&phone_id, vec![folder.clone()])
        .unwrap();

    // The phone is asked first. Declining reaches the sender as a rejection.
    let request = phone.wait(|e| match e {
        NodeEvent::TransferRequest {
            transfer_id,
            items,
            peer,
            ..
        } => Some((transfer_id, items, peer)),
        _ => None,
    });
    assert_eq!(request.2.name, "Laptop");
    assert_eq!(request.1.len(), 2);
    assert!(phone.node.respond_transfer(
        request.0,
        Decision {
            accept: false,
            always: false
        }
    ));
    let reason = laptop.wait(|e| match e {
        NodeEvent::TransferFailed {
            transfer_id,
            reason,
        } if transfer_id == transfer => Some(reason),
        _ => None,
    });
    assert!(reason.contains("declined"), "{reason}");
    assert!(!phone.downloads().join("Album").exists());

    // Second try: allow, and always allow from now on.
    let transfer = laptop
        .node
        .send_paths(&phone_id, vec![folder.clone()])
        .unwrap();
    let request_id = phone.wait(|e| match e {
        NodeEvent::TransferRequest { transfer_id, .. } => Some(transfer_id),
        _ => None,
    });
    phone.node.respond_transfer(
        request_id,
        Decision {
            accept: true,
            always: true,
        },
    );
    let received = phone.wait(|e| match e {
        NodeEvent::TransferCompleted {
            incoming: true,
            items,
            ..
        } => Some(items),
        NodeEvent::TransferFailed { reason, .. } => panic!("receive failed: {reason}"),
        _ => None,
    });
    laptop.wait(|e| match e {
        NodeEvent::TransferCompleted { transfer_id, .. } if transfer_id == transfer => Some(()),
        NodeEvent::TransferFailed { reason, .. } => panic!("send failed: {reason}"),
        _ => None,
    });
    assert_eq!(received.len(), 2);
    assert_eq!(
        std::fs::read(phone.downloads().join("Album/raw/img.jpg")).unwrap(),
        photo
    );
    assert!(phone.node.peers()[0].auto_accept);

    // Always-allowed: the next transfer arrives without a request...
    let note = laptop_root.join("note.txt");
    std::fs::write(&note, b"no prompt").unwrap();
    laptop.node.send_paths(&phone_id, vec![note]).unwrap();
    phone.wait(|e| match e {
        NodeEvent::TransferRequest { .. } => panic!("should not ask again"),
        NodeEvent::TransferCompleted { incoming: true, .. } => Some(()),
        _ => None,
    });

    // ...but a risky file still asks.
    let installer = laptop_root.join("setup.exe");
    std::fs::write(&installer, b"MZ").unwrap();
    laptop.node.send_paths(&phone_id, vec![installer]).unwrap();
    let (risky_id, flagged) = phone.wait(|e| match e {
        NodeEvent::TransferRequest {
            transfer_id, items, ..
        } => Some((transfer_id, items[0].risky)),
        NodeEvent::TransferCompleted { incoming: true, .. } => {
            panic!("risky file accepted silently")
        }
        _ => None,
    });
    assert!(flagged);
    phone.node.respond_transfer(
        risky_id,
        Decision {
            accept: false,
            always: false,
        },
    );

    // Restart both: identity and peers come back from disk, and the phone can
    // reach the laptop on its new (ephemeral) port via hints learned in hello.
    drop(laptop);
    drop(phone);
    let laptop = TestNode::start(&laptop_root, "Laptop");
    let phone = TestNode::start(&phone_root, "Phone");
    assert_eq!(laptop.node.peers().len(), 1);
    assert_eq!(phone.node.peers()[0].dev_id_hex, laptop_id);

    // Both nodes restarted on new ephemeral ports, so each one's stored hint
    // for the other is stale. Without LAN discovery (planned) the send must
    // fail cleanly rather than hang. The apps use a fixed port, covered by
    // `reconnect_after_restart_on_fixed_ports`.
    let stale = phone.node.send_text(&laptop_id, "after restart");
    assert!(stale.is_err(), "stale ephemeral port should be unreachable");

    // An unpaired device cannot open a session with the laptop.
    let stranger_root = temp_root("stranger");
    let stranger = TestNode::start(&stranger_root, "Stranger");
    assert!(stranger.node.send_text(&laptop_id, "hi").is_err());

    for root in [laptop_root, phone_root, stranger_root] {
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn reconnect_after_restart_on_fixed_ports() {
    let laptop_root = temp_root("fixed-laptop");
    let phone_root = temp_root("fixed-phone");

    let start = |root: &PathBuf, name: &str, port: u16| {
        let (tx, rx) = channel();
        let mut config = NodeConfig::new(root.join("data"), root.join("downloads"), name);
        config.listen_port = port;
        config.bind_addr = IpAddr::V4(Ipv4Addr::LOCALHOST);
        config.advertise = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
        config.discovery_bind = None;
        let node = Node::start(
            config,
            Arc::new(XorProtector),
            Arc::new(Channel(Mutex::new(tx))),
        )
        .unwrap();
        TestNode {
            node,
            events: rx,
            root: root.clone(),
        }
    };

    let laptop = start(&laptop_root, "Laptop", 0);
    let laptop_port = laptop.node.port();
    let phone = start(&phone_root, "Phone", 0);
    let phone_port = phone.node.port();
    let (phone_id, laptop_id) = pair(&laptop, &phone);
    drop(laptop);
    drop(phone);

    // Same ports after restart, as the apps use by default.
    let laptop = start(&laptop_root, "Laptop", laptop_port);
    let phone = start(&phone_root, "Phone", phone_port);
    assert_eq!(laptop.node.port(), laptop_port);

    phone.node.send_text(&laptop_id, "back again").unwrap();
    assert_eq!(
        laptop.wait(|e| match e {
            NodeEvent::TextReceived { text, .. } => Some(text),
            _ => None,
        }),
        "back again"
    );
    laptop.node.send_text(&phone_id, "welcome").unwrap();
    assert_eq!(
        phone.wait(|e| match e {
            NodeEvent::TextReceived { text, .. } => Some(text),
            _ => None,
        }),
        "welcome"
    );

    // Forgetting a peer revokes it locally: the laptop no longer accepts the
    // phone's sessions.
    assert!(laptop.node.forget_peer(&phone_id).unwrap());
    assert!(phone.node.send_text(&laptop_id, "still there?").is_err());

    let _ = std::fs::remove_dir_all(laptop_root);
    let _ = std::fs::remove_dir_all(phone_root);
}

#[test]
fn devices_find_each_other_after_address_change() {
    let laptop_root = temp_root("disc-laptop");
    let phone_root = temp_root("disc-phone");
    let laptop_beacon = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let phone_beacon = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();

    let start = |root: &Path, name: &str, me: std::net::SocketAddr, other: std::net::SocketAddr| {
        let (tx, rx) = channel();
        let mut config = NodeConfig::new(root.join("data"), root.join("downloads"), name);
        config.listen_port = 0;
        config.bind_addr = IpAddr::V4(Ipv4Addr::LOCALHOST);
        config.advertise = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
        config.discovery_bind = Some(me);
        config.discovery_targets = Some(vec![other]);
        let node = Node::start(
            config,
            Arc::new(XorProtector),
            Arc::new(Channel(Mutex::new(tx))),
        )
        .unwrap();
        TestNode {
            node,
            events: rx,
            root: root.to_path_buf(),
        }
    };

    let (phone_id, laptop_id) = {
        let laptop = start(&laptop_root, "Laptop", laptop_beacon, phone_beacon);
        let phone = start(&phone_root, "Phone", phone_beacon, laptop_beacon);
        pair(&laptop, &phone)
    };

    // Restart on new ephemeral ports: every stored address is now wrong and
    // there is no relay. Discovery must find the new ports.
    std::thread::sleep(Duration::from_millis(300));
    let laptop = start(&laptop_root, "Laptop", laptop_beacon, phone_beacon);
    let phone = start(&phone_root, "Phone", phone_beacon, laptop_beacon);
    phone.node.send_text(&laptop_id, "found you").unwrap();
    assert_eq!(
        laptop.wait(|e| match e {
            NodeEvent::TextReceived { text, .. } => Some(text),
            _ => None,
        }),
        "found you"
    );
    laptop.node.send_text(&phone_id, "and you").unwrap();
    assert_eq!(
        phone.wait(|e| match e {
            NodeEvent::TextReceived { text, .. } => Some(text),
            _ => None,
        }),
        "and you"
    );

    let _ = std::fs::remove_dir_all(laptop_root);
    let _ = std::fs::remove_dir_all(phone_root);
}
