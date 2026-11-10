# Portal

Portal is a two-device transfer tool for Windows and Android. A one-time QR
pairing establishes a mutually authenticated, end-to-end encrypted session.
After pairing, files, folders, links, text, images, and clipboard content can
move directly over the best available local path, with a relay as fallback.

**Status: Phase 1 in progress (trust boundary and ingestion). Portal is not usable yet.**
There are no installers, production transports, relay service, or shipping UI.
See [docs/PHASE_1_STATUS.md](docs/PHASE_1_STATUS.md) for current progress and
[docs/PHASE_0_REPORT.md](docs/PHASE_0_REPORT.md) for the Phase 0 baseline.

## Phase 0 results

| Area | State |
| --- | --- |
| Shared Rust core | 40 tests passing on Windows |
| Noise `XXpsk3` pairing | 3-message handshake, matching SAS, wrong-PSK rejection |
| UniFFI | Kotlin bindings generated; sync + async calls pass on JVM |
| Android core build | `aarch64-linux-android` release build succeeds |
| Windows drag spike | OLE drop registration, wide `CF_HDROP`, mouse hook verified |
| Android overlay probe | Source present; not executed without an Android device |
| Windows Tauri shell | Source scaffold only; not built |
| Cross-app Windows drag | Not tested; requires interactive drag |
| Elevated-source/UIPI drag | Not tested; requires a UIPI scenario |
| Relay | Stub only |

The Android drag overlay is **not** approved as the only ingestion path.
Portal must provide a Share-target fallback and treat overlay capture as a
best-effort enhancement. See [docs/spikes/R1-android-drag.md](docs/spikes/R1-android-drag.md).

## Repository layout

```text
crates/portal-core/      shared protocol, identity, policy, transfer logic
crates/portal-uniffi/    Kotlin FFI surface and binding generator
crates/portal-relay/     relay service (Phase 4 stub)
spikes/windows-drag/     Windows OLE drag/drop + mouse-hook spike
spikes/uniffi-kotlin/    JVM smoke test for generated Kotlin bindings
apps/android/            Android app scaffold and overlay probe
apps/windows/            Tauri 2 scaffold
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

## Security commitments

These are design requirements, not completed features:

- Device identity and session keys are never stored in plaintext.
- Pairing uses a short-lived QR secret, mutual authentication, and a SAS check.
- Relay traffic is ciphertext; the relay never receives session keys.
- Executables, scripts, and other risky files are never auto-opened.
- Received paths are sanitized against traversal and platform-reserved names.
- No telemetry, accounts, or cloud identity.

Report vulnerabilities privately; see [SECURITY.md](SECURITY.md). The threat
model is in [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Protocol](docs/PROTOCOL.md)
- [Threat model](docs/THREAT_MODEL.md)
- [Compatibility and limitations](docs/COMPATIBILITY.md)
- [Phase 0 report](docs/PHASE_0_REPORT.md)
- [Phase 1 status](docs/PHASE_1_STATUS.md)
- [Phase 0 approach and implementation notes](docs/PHASE_0_APPROACH.md)
- [R1: Android drag overlay](docs/spikes/R1-android-drag.md)
- [R2: Windows drag/drop](docs/spikes/R2-windows-drag.md)
- [R7: UniFFI](docs/spikes/R7-uniffi.md)

## License

MIT. See [LICENSE](LICENSE).
