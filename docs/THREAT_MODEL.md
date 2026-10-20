# Threat model

## Assets

- Device private keys and pairing records.
- Pairing PSKs and QR contents.
- Session keys and plaintext file contents.
- Filenames, folder structure, clipboard contents, and link metadata.
- Peer identity and usage patterns.
- Integrity of delivered files.

## Adversaries

- A passive network observer on the LAN, hotspot, or internet.
- An active network attacker who can block, inject, replay, or downgrade paths.
- A malicious or compromised relay operator.
- A malicious peer who completed pairing.
- A malicious app on either endpoint or another app that can draw overlays.
- A malicious file or filename sent by a peer.
- A person who photographs the QR code or observes the SAS screen.
- An attacker with local filesystem access to an unlocked or compromised host.

## Trust boundaries

1. QR generation/display to camera.
2. Noise handshake and encrypted session.
3. OS drag/drop, Share sheet, notifications, and overlay windows.
4. Received content versus the receiving app.
5. Client versus relay.
6. Application storage versus platform keystore.

## Threats and controls

| Threat | Required control | Phase 0 state |
| --- | --- | --- |
| Passive capture of transfers | Noise encryption; no plaintext relay | Handshake proven; transfer engine absent |
| Impersonation during pairing | Static-key authentication, PSK, SAS confirmation | Handshake + SAS derivation proven; UI confirmation absent |
| QR replay | Short TTL, single-use nonce, transcript binding, replay cache | TTL + length checks implemented; single-use/replay cache absent |
| QR shoulder surfing | Treat QR as secret, minimize lifetime, avoid logs | TTL 120s; secret-handling review pending |
| Wrong-PSK/downgrade | Fail closed on PSK or prologue mismatch | Wrong PSK rejected; prologue absent |
| Key theft at rest | OS keystore/DPAPI, encrypted database fields | Not implemented |
| Path traversal | Reject absolute paths, `..`, reserved names, invalid characters | Implemented and tested |
| Risky file execution | Never auto-open risky types; explicit confirmation | Policy implemented; UI absent |
| Malicious file content | No auto-execution, isolated previewers, OS sandboxing | Auto-open policy only; previewers absent |
| Relay metadata leakage | Opaque routing IDs, no names/identities, minimal logs | Relay absent |
| Relay DoS/abuse | Quotas, rate limits, size caps, expiry | Not implemented |
| Replay of session messages | Epoch/nonce, monotonic counters, handshake-bound keys | Not implemented |
| Overlay phishing/tapjacking | Distinct UI, no sensitive input in overlay, system indicators | Overlay is a probe only |
| Drag data disclosure | Accept only user-initiated drops; never read in background | Windows hook does not read files; overlay logs metadata only |
| Untrusted filenames in UI | Escape/limit display, no shell interpolation | Core sanitization only |
| Peer revocation | Signed revocation, local block list, key rotation | Not implemented |
| Local account compromise | OS security, locked-screen protections, key wrapping | Out of scope for Phase 0 |
| Update compromise | Signed updates, reproducible builds, pinning | Not implemented |

## Security invariants

The following must remain true as features are added:

1. Private keys and session keys never appear in plaintext storage or logs.
2. No transfer is accepted before mutual authentication and user-confirmed SAS.
3. The relay sees only ciphertext and rotating routing identifiers.
4. No risky file type is opened automatically.
5. Received paths cannot escape the selected destination directory.
6. UI text and file metadata are never interpreted as shell commands.
7. Replayed or reordered protocol messages are rejected.
8. Rate limits and size limits are enforced before unbounded allocation.
9. No telemetry or silent cloud upload is enabled by default.
10. Plugins, when added, run sandboxed without ambient filesystem or network
    access.
11. Revocation and key rotation are available before public release.
12. Security downgrades require explicit user consent and are visible.

## Known gaps

- No production key storage, secure pairing persistence, or revocation.
- No authenticated binding of QR fields to the Noise prologue.
- No replay cache or SAS confirmation UI.
- No relay, so relay confidentiality and abuse controls are unverified.
- No Android device test, including overlay permission and OEM behavior.
- No Windows cross-app or elevated-source drag test.
- No file-content sandbox or preview isolation.
- No secure deletion guarantees.
- No independent security review.

## Residual risk

A local attacker with control of an unlocked endpoint, a compromised OS, or the
ability to install a malicious overlay/accessibility service can often observe
or manipulate the UI. Portal must not claim protection against a fully
compromised endpoint. The Android build will not request accessibility
permissions; any future use of that capability requires a separate review.
