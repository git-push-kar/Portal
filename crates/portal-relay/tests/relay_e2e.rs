//! Two nodes pair on LAN, lose their LAN path, and keep working through the
//! relay. The relay only ever sees opaque mailbox IDs and ciphertext.

use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portal_core::keystore::{KeyStoreError, SecretProtector};
use portal_core::node::{Decision, Node, NodeConfig, NodeError, NodeEvent, NodeEvents};
use portal_relay::{Limits, Relay};

struct XorProtector;

impl SecretProtector for XorProtector {
    fn protect(&self, purpose: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        let mut out = purpose.to_vec();
        out.extend(plaintext.iter().map(|b| b ^ 0x5A));
        Ok(out)
    }

    fn unprotect(&self, purpose: &[u8], blob: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        let body = blob
            .strip_prefix(purpose)
            .ok_or_else(|| KeyStoreError::Unprotect("purpose".into()))?;
        Ok(body.iter().map(|b| b ^ 0x5A).collect())
    }
}

struct Events(Mutex<Sender<NodeEvent>>);

impl NodeEvents for Events {
    fn on_event(&self, event: NodeEvent) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

struct TestNode {
    node: Node,
    rx: Receiver<NodeEvent>,
}

fn start(root: &Path, name: &str, relay: Option<&str>) -> TestNode {
    start_advertising(root, name, relay, IpAddr::V4(Ipv4Addr::LOCALHOST))
}

fn start_advertising(root: &Path, name: &str, relay: Option<&str>, advertise: IpAddr) -> TestNode {
    let (tx, rx) = channel();
    let mut config = NodeConfig::new(root.join("data"), root.join("dl"), name);
    config.listen_port = 0;
    config.bind_addr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    config.advertise = vec![advertise];
    config.discovery_bind = None;
    config.relay = relay.map(str::to_string);
    let node = Node::start(
        config,
        Arc::new(XorProtector),
        Arc::new(Events(Mutex::new(tx))),
    )
    .unwrap();
    TestNode { node, rx }
}

fn wait<T>(rx: &Receiver<NodeEvent>, mut pick: impl FnMut(NodeEvent) -> Option<T>) -> T {
    loop {
        let event = rx.recv_timeout(Duration::from_secs(20)).expect("timed out");
        if let Some(v) = pick(event) {
            return v;
        }
    }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "portal-relay-e2e-{name}-{}",
        portal_core::identity::DeviceId::generate().to_hex()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Retries while the other node finishes registering on the relay.
fn send_with_retry(node: &Node, peer: &str, text: &str) -> Result<(), NodeError> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match node.send_text(peer, text) {
            Ok(()) => return Ok(()),
            Err(e) if Instant::now() > deadline => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

#[test]
fn transfers_fall_back_to_the_relay() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let relay_addr = listener.local_addr().unwrap().to_string();
    let relay = Relay::new(Limits::default());
    let server = relay.clone();
    std::thread::spawn(move || server.serve(listener));

    let laptop_root = temp("laptop");
    let phone_root = temp("phone");
    let (laptop_id, phone_id) = {
        let laptop = start(&laptop_root, "Laptop", Some(&relay_addr));
        let phone = start(&phone_root, "Phone", Some(&relay_addr));
        let (qr, _) = laptop.node.create_pairing_offer().unwrap();
        let pid = phone.node.pair_with_qr(&qr).unwrap();
        let lid = wait(&laptop.rx, |e| match e {
            NodeEvent::PairingCode { pairing_id, .. } => Some(pairing_id),
            _ => None,
        });
        wait(&phone.rx, |e| {
            matches!(e, NodeEvent::PairingCode { .. }).then_some(())
        });
        laptop.node.confirm_pairing(lid, true);
        phone.node.confirm_pairing(pid, true);
        let phone_peer = wait(&laptop.rx, |e| match e {
            NodeEvent::Paired { peer, .. } => Some(peer),
            _ => None,
        });
        let laptop_peer = wait(&phone.rx, |e| match e {
            NodeEvent::Paired { peer, .. } => Some(peer),
            _ => None,
        });
        (laptop_peer.dev_id_hex, phone_peer.dev_id_hex)
    };

    // Restart on new ports: every stored LAN hint is now stale, so the first
    // contact has to go through the relay.
    {
        let laptop = start(&laptop_root, "Laptop", Some(&relay_addr));
        let phone = start(&phone_root, "Phone", Some(&relay_addr));
        send_with_retry(&phone.node, &laptop_id, "via relay").unwrap();
        assert_eq!(
            wait(&laptop.rx, |e| match e {
                NodeEvent::TextReceived { text, .. } => Some(text),
                _ => None,
            }),
            "via relay"
        );
        assert_eq!(relay.stats.splices.load(Ordering::Relaxed), 1);

        // The encrypted hello carried fresh LAN hints, so the next message
        // goes direct and the relay is not used again.
        laptop.node.send_text(&phone_id, "direct now").unwrap();
        wait(&phone.rx, |e| match e {
            NodeEvent::TextReceived { text, .. } => Some(text),
            _ => None,
        });
        assert_eq!(relay.stats.splices.load(Ordering::Relaxed), 1);
    }

    // Now make LAN impossible: both advertise an unroutable address, so every
    // transfer must use the relay.
    let unroutable: IpAddr = "192.0.2.1".parse().unwrap();
    let laptop = start_advertising(&laptop_root, "Laptop", Some(&relay_addr), unroutable);
    let phone = start_advertising(&phone_root, "Phone", Some(&relay_addr), unroutable);
    let file = laptop_root.join("report.pdf");
    let body: Vec<u8> = (0..300_000u32).map(|i| (i % 241) as u8).collect();
    std::fs::write(&file, &body).unwrap();
    // Stored hints still point at the previous (closed) ports; one text
    // through the relay replaces them with the unroutable ones.
    send_with_retry(&laptop.node, &phone_id, "warm-up").unwrap();
    let before = relay.stats.splices.load(Ordering::Relaxed);
    laptop.node.send_paths(&phone_id, vec![file]).unwrap();
    let request = wait(&phone.rx, |e| match e {
        NodeEvent::TransferRequest { transfer_id, .. } => Some(transfer_id),
        _ => None,
    });
    phone.node.respond_transfer(
        request,
        Decision {
            accept: true,
            always: false,
        },
    );
    let items = wait(&phone.rx, |e| match e {
        NodeEvent::TransferCompleted {
            incoming: true,
            items,
            ..
        } => Some(items),
        NodeEvent::TransferFailed { reason, .. } => panic!("{reason}"),
        _ => None,
    });
    assert_eq!(std::fs::read(&items[0].path).unwrap(), body);
    assert_eq!(relay.stats.splices.load(Ordering::Relaxed), before + 1);
    assert!(relay.stats.bytes.load(Ordering::Relaxed) >= body.len() as u64);

    // An unpaired device on the same relay finds no mailbox.
    let stranger_root = temp("stranger");
    let stranger = start(&stranger_root, "Stranger", Some(&relay_addr));
    assert!(stranger.node.send_text(&laptop_id, "hi").is_err());

    relay.stop();
    for root in [laptop_root, phone_root, stranger_root] {
        let _ = std::fs::remove_dir_all(root);
    }
}
