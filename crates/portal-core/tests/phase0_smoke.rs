use portal_core::framing::{encode_frame, FrameDecoder};
use portal_core::handlers::{sanitize_rel_path, ItemKind};
use portal_core::identity::{DeviceId, DeviceIdentity};
use portal_core::pairing::{PairingHints, PairingQr, PROTOCOL_VERSION};
use portal_core::policy::{evaluate_incoming, PeerPolicy, PolicyDecision};
use portal_core::spike::run_pairing_spike;
use portal_core::transport::PathKind;

#[test]
fn phase0_pairing_and_transfer_path_smoke() {
    let laptop = DeviceIdentity::generate();
    let phone = DeviceIdentity::generate();
    let now = 1_700_000_000;
    let qr = PairingQr::new(
        *laptop.dev_id().as_bytes(),
        laptop.static_public_bytes(),
        now + 120,
        PairingHints {
            lan: vec![],
            relay: Some("wss://relay.invalid".into()),
            ble: None,
        },
    );
    let encoded = qr.to_base64url().unwrap();
    let parsed = PairingQr::from_base64url(&encoded, now).unwrap();
    assert_eq!(parsed.v, PROTOCOL_VERSION);
    assert_eq!(parsed.dev_id.as_slice(), laptop.dev_id().as_bytes());
    assert_eq!(parsed.psk_bytes().unwrap().len(), 32);

    let result = run_pairing_spike().unwrap();
    assert!(result.both_finished);
    assert_eq!(result.sas.len(), 6);
    assert_eq!(result.handshake_hash_hex.len(), 64);

    assert_ne!(laptop.dev_id(), phone.dev_id());
    assert_ne!(laptop.static_public_bytes(), phone.static_public_bytes());

    let policy = PeerPolicy::default();
    assert_eq!(
        evaluate_incoming(
            &policy,
            PathKind::Lan,
            1024,
            false,
            "notes.txt",
            ItemKind::File
        ),
        PolicyDecision::Allow
    );
    assert!(matches!(
        evaluate_incoming(
            &policy,
            PathKind::Lan,
            1024,
            false,
            "dropper.exe",
            ItemKind::File
        ),
        PolicyDecision::Confirm(_)
    ));

    assert_eq!(
        sanitize_rel_path("photos/2026/../2026/a.jpg").unwrap_err(),
        portal_core::handlers::PathError::Traversal
    );

    let mut decoder = FrameDecoder::new();
    let mut wire = Vec::new();
    encode_frame(b"phase0", &mut wire).unwrap();
    decoder.feed(&wire);
    assert_eq!(decoder.next_frame().unwrap(), Some(b"phase0".to_vec()));

    assert_eq!(
        DeviceId::from_slice(&[7u8; 16]).unwrap().as_bytes(),
        &[7u8; 16]
    );
}
