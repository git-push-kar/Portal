# Phase 1 status

**Date:** 2026-11-10
**Branch:** `phase1-trust-boundary`
**Scope:** the Phase 1 entry conditions in [PHASE_0_REPORT.md](PHASE_0_REPORT.md)
and the order in [PHASE_0_APPROACH.md §9](PHASE_0_APPROACH.md#9-phase-1-approach).
**State:** superseded by [STATUS.md](STATUS.md), which tracks all phases.
This file is the dated record of the first Phase 1 increment.

## Summary

| # | Work item | State | Evidence |
| --- | --- | --- | --- |
| 1a | CI on a hosted remote | **Open** | Repository still has no Git remote |
| 1b | 16 KiB ELF alignment | Done | Both ABIs built with `max-page-size=16384`; build scripts fail the build on any `PT_LOAD` below 16 KiB |
| 1c | Android packaging checks | Done | `scripts/check-android-package.sh` checks ELF machine vs ABI directory and page alignment; APK contains `libportal_uniffi.so` + `libjnidispatch.so` for `arm64-v8a` and `x86_64` |
| 2a | Platform keystore: Windows | Done | `keystore::DpapiProtector` (current-user DPAPI, purpose bound as entropy); real-API round-trip and persistence tests pass |
| 2b | Platform keystore: Android | Done (emulator) | `AndroidKeystoreProtector` (AES-256-GCM key in Android Keystore, StrongBox when available, purpose as AAD); identity created and reloaded on an API 37 emulator |
| 2c | QR fields bound into the handshake prologue | Done | `handshake.rs` |
| 2d | Replay cache / single-use QR | Done | `replay.rs`; reuse rejected in Rust, Kotlin/JVM, and FFI tests |
| 2e | SAS confirmation flow | Core done, **UI open** | `pairing_flow.rs`, exported as `PairingSession`; no pairing screen yet |
| 2f | Authenticated envelopes, counters, rekey | Done | `envelope.rs`; reachable only after SAS confirmation via `PairingFlow::into_session` |
| 2g | Peer persistence | **Open** | `FfiPeer` is returned to the app; nothing stores it yet |
| 3 | Android Share target | Done (text/link verified) | `ShareActivity` + `ShareIntentParser` for `SEND` / `SEND_MULTIPLE`; content-URI shares compile but were not exercised at runtime |
| 4 | Windows drop target on the real Tauri window | **Open** | Tauri shell still a scaffold |
| 5 | R1 device matrix, interactive R2/UIPI | **Open** | Needs a physical Android device and a person at the keyboard |

## What changed

### Shared core (`crates/portal-core`)

- `keystore`: `FileKeyStore<P: SecretProtector>` stores one wrapped blob per
  device ID plus a non-secret `device_id` file, writes atomically, and treats a
  blob that fails to unwrap as an error (never as a reason to mint a new
  identity). `DpapiProtector` is the Windows implementation.
- `identity`: **bug fix.** `DeviceIdentity::load_or_create` generated a new
  random device ID on first run while storing the key under the caller's ID, so
  the first-run identity and every later load disagreed on `dev_id`. The test
  only compared public keys. It now keeps the caller's ID and the test asserts
  it.
- `pairing_flow`: added `into_session()`, which returns a `SecureSession` only
  in the `Confirmed` phase.

### FFI (`crates/portal-uniffi`)

New exported API, used from Kotlin:

| Type | Purpose |
| --- | --- |
| `FfiSecretProtector` (foreign trait) | Implemented in Kotlin; Rust calls it to wrap/unwrap the static key |
| `PortalDevice` | `open(dataDir, protector)`, `deviceIdHex`, `fingerprint`, `createPairingOffer`, `startInitiator`, `startResponder` |
| `PairingSession` | `writeMessage`, `readMessage`, `phase`, `sas`, `confirm`, `reject`, `openChannel` |
| `SecureChannel` | `seal`, `open`, `epoch`, `rekeyRequired` |
| `FfiException` | `Keystore`, `Pairing`, `Channel`, `InvalidState`, each with `detail` |

Error fields are named `detail`, not `message`: a field called `message`
collides with `Throwable.message` in the generated Kotlin and does not compile.

### Android (`apps/android`)

- `AndroidKeystoreProtector`: blob is `version(1) || iv(12) || ct || tag(16)`.
- `PortalCore`: opens the identity under `noBackupFilesDir/identity`.
- `ShareActivity`, `SharedItem`, `ShareIntentParser`: reads metadata only
  (display name, size, MIME), caps at 500 items, ignores non-`content:` URIs,
  classifies a single http(s) URL as a link. Sending is disabled until pairing
  UI and the transfer engine exist.
- ABI filters now include `x86_64` for the emulator.

## Verification

```text
cargo fmt --all -- --check                                   exit 0
cargo clippy --workspace --all-targets -- -D warnings       exit 0
cargo test --workspace
  portal-core unit tests                                     74 passed
  phase0 integration test                                     1 passed
  portal-uniffi tests                                         5 passed
```

Kotlin/JVM against the Windows DLL (`spikes/uniffi-kotlin`):

```text
kotlin_ffi=ok version=0.1.0 sync_sas=752870 async_sas=497466 messages=3
kotlin_pairing=ok sas=941540 callbacks=2 replay_rejected=true qr_reuse_rejected=true
```

Android cross-build (NDK 30.0.16248370, API 29):

```text
target/aarch64-linux-android/release/libportal_uniffi.so: 16 KiB page alignment ok
target/x86_64-linux-android/release/libportal_uniffi.so: 16 KiB page alignment ok
check-android-package.sh --lib <arm64 lib> x86_64   -> fails (ABI mismatch detected)
```

Gradle `:app:assembleDebug` (Gradle 8.11.1, AGP 8.7.3, JDK 21): `BUILD SUCCESSFUL`.
This is the first time the Android app has compiled.

Emulator (`Medium_Phone_API_37.0`, x86_64, 4 KiB pages):

```text
no_backup/identity/device_id                    32 bytes
no_backup/identity/<dev_id>.key                 61 bytes  (1 + 12 + 32 + 16)
Share link  -> "Link / https://example.com/doc", fingerprint 05c08f84d22bc45b
force-stop, share text -> "Notes / meeting notes from today", fingerprint 05c08f84d22bc45b
```

No Portal crash or `UnsatisfiedLinkError` in logcat.

## Known gaps and caveats

- **CI still never executed** (no remote).
- The emulator has 4 KiB pages; loading on a real 16 KiB-page device is still
  unverified even though alignment is correct.
- AGP prints "Unable to strip libportal_uniffi.so" because `ndkVersion`
  pins 27.2.12479018 and only NDK 30 is installed locally. Packaging is
  otherwise unaffected.
- `scripts/generate-bindings.ps1` fails to link `uniffi-bindgen` with the
  MinGW on PowerShell's `PATH` in this environment; the same steps succeed in
  Git Bash.
- Content-URI shares (files, images, `SEND_MULTIPLE`) are not runtime-tested;
  the shell cannot grant a URI to another app.
- Peer persistence, pairing UI, transport, and the transfer engine do not exist.
- Keys are not yet rotated or revocable.

## Next

1. Add a Git remote and run CI.
2. Pairing screens: QR display/scan, SAS display and confirmation, and peer
   storage (encrypted database fields per the threat model).
3. Windows: DPAPI-backed identity in the Tauri shell and the native drop target
   on its window, then the interactive R2/UIPI procedure.
4. Physical-device R1 matrix and file/image Share runtime tests.
