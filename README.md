# Portal

Portal is a two-device transfer tool for Windows and Android. A one-time QR
pairing establishes a mutually authenticated, end-to-end encrypted session.
After pairing, files, folders, links, text, images, and clipboard content can
move directly over the best available local path, with a relay as fallback.

**Status: working end to end on LAN, with relay fallback.** Pairing, text,
links, files, folders, images, and the clipboard work between the Windows app
and the Android app. Windows installs per user with a script and runs in the
tray; Android installs from an APK. There are no signed builds or store
listings yet. See [docs/STATUS.md](docs/STATUS.md) for every phase, what is
verified, and what is not.

**New here? Read the [user guide](docs/USAGE.md)**: install, pair, send,
receive, background behaviour, and troubleshooting.

## What works

| Area | State |
| --- | --- |
| Pairing | QR (`portal://pair/…`) + Noise XXpsk3 + 6-digit code confirmed on both devices |
| Key storage | Windows DPAPI; Android Keystore (AES-GCM wrap); never plaintext |
| Sessions | Noise IK between paired devices; replay-protected envelopes |
| Transfers | Text, links, files, folders, images; BLAKE3-verified; safe names; no overwrite |
| Drag to send (Windows) | Drag anything until the pointer hits the top edge of the screen: a half-circle portal opens under the pointer; drop to send. Dragging below the portal closes it. Text selection and window moves never open it. Appearance can move the gate to the right edge, or use both |
| Drag to send (Android) | With the overlay permission, drag a link, text, or file to the top of the screen and drop it into the portal |
| Receiving | Text/links arrive as notifications with Copy / Open; files ask first (Allow / Deny / Always allow; unsafe types always ask), show progress if slow, then a “Received” notification |
| Windows app | Portal-themed window, pairing, drop-to-send, compose box, Send clipboard (files, images, text), activity feed, pop-up notifications |
| Windows background | Tray icon, close-to-tray, Start with Windows, keep-alive task that restarts Portal if it stops, single instance, near-zero CPU while hidden |
| Android app | Portal-themed app, scan/paste/link pairing, Share target with Direct Share, “Send files…”, gate overlay, inbox, background service that survives reboots |
| Discovery | Paired devices find each other on the LAN after address changes |
| Relay | Optional; rotating mailbox IDs; sees only ciphertext |
| Tests | 100+ Rust tests incl. two-node LAN and relay e2e; Kotlin JVM e2e |

## Repository layout

```text
crates/portal-core/      shared protocol, identity, policy, transfer logic
crates/portal-uniffi/    Kotlin FFI surface and binding generator
crates/portal-relay/     relay server (rendezvous + blind splice)
spikes/windows-drag/     Windows OLE drag/drop + mouse-hook spike
spikes/uniffi-kotlin/    JVM smoke test for generated Kotlin bindings
apps/android/            Android app (Kotlin/Compose)
apps/windows/            Windows app (Tauri 2)
bindings/kotlin/         generated UniFFI bindings (not committed)
scripts/                 local Android and binding build helpers
docs/                    architecture, protocol, threat model, spike reports
```

## Build and test

Windows prerequisites:

- Rust stable with the `x86_64-pc-windows-gnu` target
- A working MinGW-w64 GNU linker, or the MSVC Build Tools
- Android NDK r27+ for Android builds
- JDK 17+ for later Android tooling

```powershell
cargo test --workspace
cargo build -p portal-uniffi --release
```

Generate Kotlin bindings:

```powershell
./scripts/generate-bindings.ps1
```

Cross-compile the shared core and UniFFI library for Android:

```powershell
$env:ANDROID_NDK_HOME = 'C:\path\to\android-ndk-r27c'
./scripts/build-android.ps1
```

The output is `target/aarch64-linux-android/release/libportal_uniffi.so`.
Copy it into the Android app's `jniLibs/arm64-v8a/` directory before building
the APK.

On Linux/macOS, use `scripts/build-android.sh`. The workspace also builds with
the MSVC toolchain on Windows.

Run the Windows app (development):

```powershell
cd apps/windows/src-tauri
cargo run
```

Install it for everyday use (per user, no admin; starts in the tray at
sign-in and keeps itself running):

```powershell
cd apps/windows/src-tauri
cargo build --release
cd ../../..
powershell -ExecutionPolicy Bypass -File scripts/install-windows.ps1
```

Install a release build only: a debug build opens a console window, and
closing it ends Portal. `scripts/uninstall-windows.ps1` removes Portal
(`-RemoveData` also deletes pairings).

Build the Android APK: see [apps/android/README.md](apps/android/README.md).

With the GNU toolchain, put a binutils 2.30+ MinGW first on `PATH`; an older
`dlltool` cannot create the import libraries the `windows` crates need.

Run a relay (optional):

```powershell
cargo run -p portal-relay -- --listen 0.0.0.0:47200
```

Point the Windows app at it with `PORTAL_RELAY=host:47200` or a one-line
`%LOCALAPPDATA%\Portal\relay.txt`; on Android, use **Relay (optional)** in
the app.

## Security commitments

Implemented and tested:

- Device identity and peer records are never stored in plaintext.
- Pairing uses a short-lived, single-use QR secret, mutual authentication,
  and a SAS check confirmed on both devices.
- Relay traffic is end-to-end encrypted; the relay never receives keys,
  names, or file metadata.
- Executables, scripts, and other risky files are never auto-opened.
- Received paths are sanitized against traversal and platform-reserved names.
- No telemetry, accounts, or cloud identity.

Report vulnerabilities privately; see [SECURITY.md](SECURITY.md). The threat
model is in [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).

## Documentation

- [User guide](docs/USAGE.md)
- [Windows app](apps/windows/README.md)
- [Android app](apps/android/README.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Protocol](docs/PROTOCOL.md)
- [Threat model](docs/THREAT_MODEL.md)
- [Compatibility and limitations](docs/COMPATIBILITY.md)
- [Project status (all phases)](docs/STATUS.md)
- [Phase 0 report](docs/PHASE_0_REPORT.md)
- [Phase 1 status](docs/PHASE_1_STATUS.md)
- [Phase 0 approach and implementation notes](docs/PHASE_0_APPROACH.md)
- [R1: Android drag overlay](docs/spikes/R1-android-drag.md)
- [R2: Windows drag/drop](docs/spikes/R2-windows-drag.md)
- [R7: UniFFI](docs/spikes/R7-uniffi.md)

## License

MIT. See [LICENSE](LICENSE).
