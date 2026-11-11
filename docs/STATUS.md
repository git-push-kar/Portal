# Project status

**Updated:** 2026-11-11
**Branch:** `phase1-trust-boundary`

This is the single place that tracks every phase. Earlier documents
([PHASE_0_REPORT.md](PHASE_0_REPORT.md), [PHASE_1_STATUS.md](PHASE_1_STATUS.md))
are kept as dated records.

## Phases

| Phase | Scope | State |
| --- | --- | --- |
| 0 | Repo, shared core, UniFFI bridge, platform risk spikes | **Done** (2026-10-20, conditional GO) |
| 1 | Trust boundary: platform key storage, QR-bound handshake, replay cache, SAS confirmation on both sides, authenticated envelopes, encrypted peer store; Share target; packaging checks; CI | **Done**, except the physical-device R1 matrix and interactive R2/UIPI checks |
| 2 | LAN transport, session protocol, transfer engine: text, links, files, folders | **Done** for LAN; resume and LAN discovery open |
| 3 | Apps: Windows (Tauri) and Android pairing, send, receive, inbox | **Done** as working apps; tray, notifications, settings UI open |
| 4 | Relay: rendezvous by rotating mailbox ID, blind splice, abuse limits | **Done** (server + client + fallback); deployment open |
| Later | Installers and code signing, revocation sync, previews/sandboxing, clipboard sync, background service on Android, mDNS discovery, resume | Not started |

Phases 2 and 3 were not named in the Phase 0 documents; they are defined here
by what was built.

## Drag, notify, ask (2026-11-11)

| Feature | Verified |
| --- | --- |
| Phone gate: global drag opens a half-circle portal; drop sends | Emulator (drag test source) → Windows pop-up → Copy puts it on the clipboard |
| Windows gate: any drag shows the portal at the top; drop sends text, links, or files | Simulated pointer drags → emulator notification / request |
| Received text and links → notification with Copy (and Open) | Both platforms |
| Incoming files ask first; “Always allow” per device (risky files still ask) | Core tests + both apps; 75 KB and 60 MB transfers, checksums match |
| Progress only when a transfer runs longer than ~1 s; “Received” afterwards | 60 MB Windows → emulator showed live progress then “Received” |
| Portal look across both apps (theme, ring, send/receive animations) | Screenshots |

Limits found while testing:

- Android routes drags to other apps only when the source app starts a
  global drag; many apps do not. WhatsApp's phone app does not, so its chats
  and media cannot be dragged into the phone gate. For those apps the share
  sheet is the path, and each paired computer is a Direct Share target at the
  top of it: one tap sends, with no extra Portal screen.
- Files dragged into the phone gate (from apps that do start global drags,
  e.g. Files, Photos and Chrome in split screen, Samsung DeX) are received by
  a transparent Activity that takes the drag's read permission and copies the
  files before sending. App icons/shortcuts are ignored.
- The Windows gate shows faintly for any left-button drag (for example text
  selection), because Windows has no “drag started” event. It never reads
  anything until something is dropped into it.
- Windows silently removes low-level mouse hooks that answer late; the hook
  now runs on its own thread and is re-registered every 30 s.

## LAN discovery (2026-11-12)

Paired devices find each other again after an IP or port change, without a
relay: UDP beacons on port 47101 carry only per-pair tags derived from the
pair's X25519 secret, rotating every 10 minutes, so other machines on the
network cannot tell who is there. When every stored address fails, a node
broadcasts a query and retries within 1.5 s before trying the relay.
Verified by `devices_find_each_other_after_address_change` (both nodes
restart on new ports, no relay). On Android the service holds a Wi-Fi
multicast lock so beacons are not filtered.

## What works end to end

Verified on this machine:

| Path | Evidence |
| --- | --- |
| Two nodes pair over TCP, both users confirm, peers persist encrypted | `crates/portal-core/tests/lan_e2e.rs` |
| Text, links, nested folders, empty files, name collisions | `lan_e2e.rs`, `engine.rs` tests |
| Restart → reconnect from stored identity and peers | `lan_e2e.rs` (fixed ports) |
| Replayed QR, unpaired device, forgotten peer, impostor key: refused | `lan_e2e.rs`, `conn.rs` tests |
| Traversal names, tampered bytes: rejected, nothing written | `engine.rs` tests |
| Relay fallback, then back to direct LAN once fresh hints arrive | `crates/portal-relay/tests/relay_e2e.rs` |
| Relay limits: unknown mailbox, unanswered connect, per-IP cap | `portal-relay` unit tests |
| Kotlin drives pairing, callbacks, and errors through the JVM bindings | `spikes/uniffi-kotlin/PairingMain.kt` |
| **Windows app ↔ Android emulator**: pairing with matching SAS on both screens (`118 498`), then text phone → PC | Manual run, 2026-11-11 (see below) |
| DPAPI-protected identity on Windows; Android Keystore identity on API 37 | `keystore.rs` tests; emulator run |

Cross-device run details: the Windows app showed a QR whose link was opened
on the emulator (`portal://pair/…`); both screens showed the same code;
confirming on both stored each other as peers; a text shared from the
emulator appeared in the Windows activity feed.

The same run found and fixed a crash: a Kotlin exception from a non-`Result`
UniFFI callback aborted the app. Item metadata is now resolved through
fallible calls before a transfer starts, Kotlin callbacks never throw, and
release builds unwind instead of aborting.

## Not verified

- Windows → emulator direction: the emulator's NAT address is not reachable
  from the host. Covered by the loopback e2e tests, not by the apps.
- Physical Android device (the R1 drag matrix, 16 KiB-page loading, real
  Wi-Fi). A Galaxy M55s was paired with the Windows app during the session,
  but no transfers were exercised on it.
- Interactive Windows drag from other apps and from elevated processes (UIPI).
- The relay over the internet (only loopback).
- CI for the two app jobs is configured; see the Actions tab for results.

## Known gaps

| Gap | Impact |
| --- | --- |
| No transfer resume | An interrupted transfer starts over |
| No Android foreground service | The phone receives only while Portal is running |
| Relay without TLS | Payloads are end-to-end encrypted; mailbox IDs are visible on the path |
| No installers / signing | Built from source only |
| Forgetting a peer is local | The other device keeps its record until it is forgotten there too |
