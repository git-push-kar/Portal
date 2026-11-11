# Protocol

This document separates what is implemented from what is planned.
Protocol version 1 is not final and must not be deployed.

## Pairing payload

The QR payload is CBOR, encoded with unpadded base64url. Field names are the
Rust struct field names:

```cddl
pairing = {
  v: uint,              ; protocol version, currently 1
  dev_id: bytes .size 16,
  static_pub: bytes .size 32,
  psk: bytes .size 32,
  exp: uint,            ; Unix seconds
  hints: {
    lan: [* { ip: tstr, port: uint }],
    relay: tstr / null,
    ble: bytes .size 8 / null
  }
}
```

Rules:

- `v` must equal `1`.
- `dev_id`, `static_pub`, and `psk` must be exactly the stated lengths.
- `exp` must be greater than the receiver's current time.
- The payload lifetime is 120 seconds at creation.
- The PSK is zeroized when the payload object is dropped.
- Receivers must reject duplicate, truncated, or trailing CBOR data and enforce
  a small maximum payload size. The current parser delegates to `ciborium` and
  does not yet enforce a wire-size ceiling.
- A QR code is a bearer secret. It must not be logged, uploaded, or included in
  crash reports.

The current implementation does not include a signature over the QR. The Noise
handshake authenticates the static keys; binding the full QR payload into the
handshake prologue is required before release.

## Pairing handshake

Implemented (`handshake.rs`, `pairing_flow.rs`, `conn.rs`):

```text
Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s
```

- Three messages: initiator to responder, responder to initiator, initiator to
  responder.
- The PSK is installed at position 3.
- Both sides must report `is_handshake_finished()`.
- A wrong PSK must abort before the handshake completes.
- The handshake hash must match on both sides.

Also implemented:

- A versioned prologue (`portal/pairing/v1`) binds `v`, `dev_id`,
  `static_pub`, and `exp` from the QR, so devices holding different payloads
  cannot complete a handshake even with the same PSK.
- The scanner records each payload in a replay cache before any handshake
  work; a second use is refused.
- The scanner checks that the static key and device ID proven by the
  handshake are the ones in the QR.
- After both users accept the SAS, each side sends `PairingConfirmed{name}`
  inside the new encrypted channel. A peer is stored only when both
  confirmations arrive; a rejection or silence stores nothing.
- The QR is rendered as `portal://pair/<code>` so a phone camera can open
  Portal. The link only pre-fills the code; the user still confirms the SAS.

Still open: key erasure/ratcheting for long-lived reconnects.

## Sessions between paired devices

```text
Noise_IK_25519_ChaChaPoly_BLAKE2s, prologue "portal/session/v1"
```

- The connecting side knows the listener's static key from its peer store.
  Message 1 carries its device ID; message 2 carries the listener's.
- The listener completes the handshake only for a static key it has paired
  with, and the device ID must match the stored record.
- Each connection starts with a plaintext preface
  `"PRTL" || version(1) || mode(1)`; mode 1 is pairing, mode 2 is session.
- The first application message in each direction is `Hello{v, name, lan}`.
  `lan` updates the peer's stored address hints; the address the peer actually
  connected from is preferred.

## SAS

```text
sas = decimal(BLAKE2s-256(handshake_hash)[0..4] as big-endian % 1_000_000)
```

The result is always six digits, including leading zeroes. Both devices display
it. The user confirms equality out of band before the peer is trusted. The SAS
is a human-verifiable check, not a replacement for the cryptographic handshake.

## Record framing

Implemented:

```text
+----------------------+------------------------+
| length: u32 (BE)     | payload: length bytes  |
+----------------------+------------------------+
```

- A frame may be up to 1 MiB.
- A declared length above the limit is rejected before buffering the payload.
- The decoder handles fragmented and coalesced input.
- Inside a session each frame carries one envelope:
  `ChaChaPoly(version(1) || epoch(4) || counter(8) || message)`. Receivers
  reject other epochs, replays, and counters older than the 1024-message
  window. Envelopes are capped at 60 KiB of plaintext.

Messages (`wire.rs`), CBOR, validated after decoding and before use:

| Message | Limits |
| --- | --- |
| `Hello{v, name, lan}` | name ≤ 255 B, ≤ 8 hints |
| `PairingConfirmed{name}`, `PairingRejected` | name ≤ 255 B |
| `Text{id, text}` / `Url{id, url}` → `Ack{id}` | text ≤ 48 KiB; URL http(s) only, ≤ 8 KiB |
| `Offer{id, items}` → `Accept{id}` / `Reject{id, reason}` | 1–1000 items, name ≤ 1020 B, size ≤ 64 GiB |
| `Chunk{id, item, offset, data}` | 1–48 KiB, contiguous, in item order |
| `Complete{id, ok, reason}` | reason ≤ 256 B |
| `Cancel{id}`, `Ping`, `Pong`, `Close` | — |

Clipboard sync is not implemented.

## Transfer integrity

Implemented (`engine.rs`):

```text
BLAKE3(file contents)
```

- The sender hashes each item and sends size and fingerprint in the offer.
- The receiver sanitizes every name (traversal, absolute paths, reserved
  names, control characters) and rejects the whole offer on any failure,
  before writing anything.
- Data is written to a private staging directory; each item is hashed as it
  arrives and compared with the offer. Any mismatch discards everything and
  reports `Complete{ok: false}`.
- Verified files are moved into the destination, keeping folder structure,
  and never overwrite: `name (1).ext`, `name (2).ext`, ...
- Risky names (executables, scripts, double extensions) are flagged; nothing
  is ever opened automatically.

Not implemented: resume of interrupted transfers.

## Path hints and selection

The QR may advertise LAN endpoints, a relay URL, and an 8-byte BLE hint. These
are hints, not authenticated identities. A peer is authenticated only by the
Noise handshake and SAS confirmation.

Selection priority is LAN, hotspot, Wi-Fi Direct, WebRTC, relay, then BLE. The
selection algorithm must honor metered/roaming restrictions and never downgrade
to relay without a user-visible reason.

LAN discovery (`discovery.rs`): UDP beacon
`"PRTB" || v1 || flags || port || count || tags`, one 16-byte tag per paired
peer, `tag = BLAKE3-keyed(derive_key("portal lan beacon v1", X25519(a, B)),
sender_dev_id || 10-minute period)`. Beacons go to the limited and /24
broadcast addresses on port 47101 every 15 s; flag 1 asks peers to answer.

Implemented today: stored LAN hints, then a discovery query, then relay. A node tries each stored LAN hint
with a 3-second timeout and falls back to the relay if one is configured.
Pairing never uses the relay.

## Relay protocol

Implemented (`portal-core/src/relay.rs`, `crates/portal-relay`):

```text
client -> relay  "PRLY" || v1 || op
  op 1 LISTEN   count(u8) || count * mailbox(32)     ; long-lived
  op 2 CONNECT  mailbox(32)
  op 3 ACCEPT   ticket(16)
relay -> client
  0x10 NOTIFY mailbox || ticket   0x11 PING   0x20 OK   0x21 NOT_FOUND   0x22 REFUSED
```

```text
mailbox = BLAKE3-keyed(derive_key("portal relay mailbox v1", X25519(a, B)),
                       listener_dev_id || hour)
```

- Only the two paired devices can compute a mailbox ID. IDs rotate hourly;
  listeners register the previous, current, and next hour to absorb skew.
- After `OK` the relay splices the two TCP streams. The devices then run the
  normal preface + Noise IK session through it, so names, file metadata,
  LAN hints, and content are end-to-end encrypted.
- The relay sees IP addresses, mailbox IDs, timing, and byte counts. It keeps
  them in memory only and reports aggregate counters, not per-connection logs.
- Limits: 64 connections per IP, 10,000 listeners, 1,000 pending connects,
  15 s to accept, 5 min idle, 8 GiB per splice, 30 s keepalive.

Not implemented: TLS to the relay (the payload is already end-to-end
encrypted; TLS would hide mailbox IDs from on-path observers), and quotas
beyond per-IP limits.

## Versioning

`v` is carried in the pairing payload and prologue, the connection preface,
the envelope header, and `Hello`. A peer that does not support a version fails
closed with an error.
