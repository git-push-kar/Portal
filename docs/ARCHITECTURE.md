# Architecture

Portal is a two-device product with one shared protocol core and thin,
platform-specific applications.

## Components

```text
Windows (Tauri 2)                     Android (Kotlin/Compose)
  UI + tray + Explorer integration      UI + Share target + optional overlay
  local storage + OS keychain           local storage + Android Keystore
              \                              /
               \---- UniFFI (Kotlin) --------/
                            |
                     portal-core (Rust)
        identity | pairing | session | policy | transfer | store
                            |
        LAN | hotspot | Wi-Fi Direct | WebRTC | relay | BLE
                            |
                     portal-relay (Rust)
```

### `portal-core`

The authoritative protocol implementation. It owns:

- device identity and peer records,
- QR pairing payloads and validation,
- Noise handshake and SAS derivation,
- framed encrypted sessions,
- path selection policy,
- transfer offers, chunk accounting, and resume metadata,
- filename/path policy and risky-file decisions,
- event and persistence interfaces.

It has no UI dependencies and is compiled for the native host and Android.

### `portal-uniffi`

A narrow Kotlin-facing API. Phase 0 exposes `coreVersion`, a synchronous
pairing spike, and an asynchronous pairing spike. Production APIs will expose
typed results and must not place secrets in log strings.

### `apps/android`

Kotlin/Compose shell. The Phase 0 probe demonstrates:

- a foreground service with an overlay window,
- `View.OnDragListener` receiving global drag events,
- metadata-only logging of dropped items.

It does not read file contents. The overlay is not a supported ingestion
guarantee; the Share target is the intended primary path.

### `apps/windows`

Tauri 2 shell. Phase 0 includes a scaffold only. The verified drag behavior
lives in `spikes/windows-drag/`: an OLE `IDropTarget`, a hidden message window,
a synthetic wide `CF_HDROP` parser test, and a `WH_MOUSE_LL` hook lifecycle.

### `portal-relay`

Planned rendezvous and encrypted-byte forwarding service. The current binary is
a placeholder. The relay must never receive session keys or plaintext metadata.

## Pairing flow

1. The initiator creates a random 32-byte pairing PSK and a 120-second QR
   payload containing its device ID, static public key, PSK, expiry, and
   candidate path hints.
2. The other device scans the QR. The QR is treated as a secret because it
   contains the PSK.
3. Both devices run the Noise `XXpsk3` handshake over the best available path.
   The PSK proves possession of the QR; the static keys authenticate the
   devices.
4. Both sides derive a 6-digit SAS from the handshake transcript. The user
   compares the two displays. A mismatch aborts pairing.
5. Only after SAS confirmation is the peer record persisted.

The current spike proves steps 3-4 with fixed test keys. It does not yet bind
the QR fields into a production prologue, verify SAS in a UI, or persist keys
securely. Those are Phase 1 requirements.

## Session and transfer model

- A session is an ordered, encrypted byte stream.
- Messages are length-prefixed frames with a 1 MiB protocol ceiling.
- Transfer offers describe item count, total bytes, names, and content types.
- Files are split into chunks with per-chunk acknowledgements and integrity
  checks. Chunk accounting is implemented in the core; the network transfer
  engine is not.
- Folder structure is carried as relative paths and each component is
  sanitized on receipt.
- A paused or interrupted transfer is resumable only from verified chunk
  boundaries.
- Risky files are saved and surfaced for an explicit decision; they are never
  auto-opened.
- On Android, received documents will be written through MediaStore/SAF rather
  than arbitrary filesystem paths.

## Path selection

Priority is:

1. LAN
2. Phone hotspot
3. Wi-Fi Direct
4. WebRTC
5. Relay
6. BLE side channel (small control payloads only)

Selection also considers RTT, estimated throughput, metered status, reliability,
and an explicit user preference. The final policy must explain fallback to the
user and must not silently switch to a metered path when the peer policy forbids
it.

## Storage

The local SQLite schema covers devices, pairings, transfers, transfer chunks,
events, peers, settings, and a full-text index. Schema initialization and
migration tooling are not yet wired to an app. Secret key material must be
wrapped by the platform keystore, never stored as plaintext database values.

## Trust boundaries

- QR display and camera: the QR secret can be photographed.
- Noise session: all transfer payloads and metadata cross this boundary.
- OS UI: overlay windows and notifications can be spoofed by other apps.
- Received content: untrusted bytes and untrusted filenames.
- Relay: untrusted infrastructure that must remain unable to decrypt traffic.
- Platform storage: files may be readable by other apps if placed in shared
  storage.

## Deliberately deferred

Packaging, code signing, relay deployment, NAT traversal, platform keystores,
revocation, full UI, Share target, previewers, OCR/translation, plugin sandbox,
and end-to-end integration tests are not Phase 0 deliverables.
