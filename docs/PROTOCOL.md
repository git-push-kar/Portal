# Protocol

This document separates what is implemented in Phase 0 from what is planned.
Protocol version 1 is not final and must not be deployed.

## Pairing payload

The QR payload is canonical CBOR, encoded with unpadded base64url. Field names
are the Rust struct field names:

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

Implemented spike parameters:

```text
Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s
```

- Three messages: initiator to responder, responder to initiator, initiator to
  responder.
- The PSK is installed at position 3.
- Both sides must report `is_handshake_finished()`.
- A wrong PSK must abort before the handshake completes.
- The handshake hash must match on both sides.

The final protocol will add:

- a versioned prologue binding `v`, roles, `dev_id`, `static_pub`, and `exp`,
- explicit rejection of replayed QR payloads,
- authenticated confirmation of the SAS,
- key erasure and ratcheting policy for reconnects,
- transcript binding for the first application message.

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
- Frames inside an established session carry ciphertext. The Noise transport
  state is not yet wired to the frame decoder.

Planned message classes (not implemented):

- `offer`, `accept`, `reject`, `cancel`,
- `chunk`, `chunk_ack`, `complete`, `verify`,
- `text`, `url`, `clipboard`,
- `ping`, `pong`, `close`,
- `error`.

Every message must be CBOR with a bounded schema, a request ID, and a session
epoch. Unknown fields are ignored only after schema validation. Decoders must
enforce item counts and string/byte-array limits before allocation.

## Transfer integrity

Planned per-item fingerprint:

```text
BLAKE3(file contents)
```

- The sender provides size and fingerprint in the offer.
- Each chunk is verified against the item fingerprint at completion.
- A mismatch discards the item and reports a typed error.
- Resume state records only verified byte ranges.
- Chunk sizes are negotiated and bounded; they are not assumed to fit one
  network packet.

## Path hints and selection

The QR may advertise LAN endpoints, a relay URL, and an 8-byte BLE hint. These
are hints, not authenticated identities. A peer is authenticated only by the
Noise handshake and SAS confirmation.

Selection priority is LAN, hotspot, Wi-Fi Direct, WebRTC, relay, then BLE. The
selection algorithm must honor metered/roaming restrictions and never downgrade
to relay without a user-visible reason.

## Relay protocol

Not implemented. Requirements:

- The relay forwards opaque ciphertext and cannot derive session keys.
- Routing identifiers rotate and are not stable device IDs.
- Upload/download limits, per-IP quotas, and replay protection are enforced.
- The relay retains the minimum metadata required for operation and documents
  its retention policy.
- Clients must not reveal filenames, content types, or peer identities to the
  relay.

## Versioning

`v` is carried in the pairing payload. A future handshake prologue and message
envelope must also carry it. A peer that does not support the selected version
must fail closed with a clear user-facing message.
