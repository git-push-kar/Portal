# Phase 0 report

**Date:** 2026-10-20
**Scope:** repository foundation, shared-core build, UniFFI bridge, risk spikes,
and written platform verdicts.
**Phase 1 status:** not started.
**Method and tooling:** see [PHASE_0_APPROACH.md](PHASE_0_APPROACH.md).

## Verdict

**GO for Phase 1, with mandatory design constraints.**

- The shared Rust core compiles and its Phase 0 tests pass on Windows.
- The core and UniFFI library cross-compile for Android `aarch64` API 29.
- Kotlin bindings compile and execute both sync and async calls on the JVM.
- Windows OLE drop-target and wide `CF_HDROP` handling are machine-verified.
- The Android overlay is **not** approved as the primary ingestion path. Portal
  must implement a Share target and treat overlay capture as best-effort.
- Interactive Windows cross-app/UIPI tests and all Android device tests remain
  open. They are Phase 1 gates, not Phase 0 passes.

## Exit criteria

| Criterion | Evidence | Status |
| --- | --- | --- |
| Repository structure and shared core | Workspace, core crates, app/spike layout | Pass |
| CI configuration | `.github/workflows/ci.yml` | Configured; not run remotely |
| Windows core build/tests | 43 workspace tests pass; 40 core tests | Pass |
| Android core build | `libportal_uniffi.so`, 948,528 bytes, aarch64 API 29 | Pass |
| UniFFI hello-world | Rust tests + Kotlin/JVM sync and async calls | Pass |
| R1 Android overlay report | `docs/spikes/R1-android-drag.md` | Report pass; runtime no-go as primary |
| R2 Windows drag report | `docs/spikes/R2-windows-drag.md` | Machine checks pass; manual cases open |
| R7 UniFFI report | `docs/spikes/R7-uniffi.md` | Pass |
| Written go/no-go | This document | Pass |
| Phase integration test | `crates/portal-core/tests/phase0_smoke.rs` | Pass |

The repository has no Git remote, so the CI workflow could not be executed
remotely. The same format, clippy, and test commands were run locally.

## Verification

Environment:

```text
Windows 11 Home Single Language 10.0.26200
rustc 1.99.1 x86_64-pc-windows-gnu
cargo 1.99.1
Android NDK 27.2.12479018 (r27c)
OpenJDK 21.0.11
kotlinc-jvm 1.7.10 (local JVM smoke test only)
```

Commands and results:

```text
cargo fmt --all -- --check
  exit 0

cargo clippy --workspace --all-targets -- -D warnings
  exit 0

cargo test --workspace
  portal-core unit tests:     39 passed
  phase0 integration test:     1 passed
  portal-uniffi tests:         3 passed
  other test binaries:         0 tests
  total:                      43 passed, 0 failed
```

Windows drag spike:

```text
ole_initialize=ok
dropfiles_size=20
hdrop_count=1
hdrop_wide=true
hdrop_parsed=C:\Users\Public\portal-spike.txt
register_drag_drop=ok
revoke_drag_drop=true
mouse_hook_install=ok
mouse_hook_uninstall=true
cross_app_delivery=not_tested_requires_interactive_drag
elevated_source=not_tested_requires_uipi_scenario
```

Kotlin/JVM bridge:

```text
kotlin_ffi=ok version=0.1.0 sync_sas=357903 async_sas=311141 messages=3
```

Android cross-build:

```text
cargo build -p portal-core -p portal-uniffi --target aarch64-linux-android --release
libportal_uniffi.so    948528 bytes
```

## Findings

### R2: Windows

The OLE drop target registers and revokes successfully, the hidden window
exists, the low-level mouse hook installs/removes, and a synthetic wide
`CF_HDROP` parses to the exact input path. A pointer bug in the spike was found
and fixed; the original code copied the `Vec` header rather than its buffer.

No real drag was performed. Cross-app delivery, multi-file drops, elevated
sources/UIPI, and real hook behavior are unverified.

### R1: Android

Only source-level work exists. The probe uses an overlay plus
`View.OnDragListener` and logs metadata without reading files. Android only
routes a global drag to another window when the source app starts one with
`DRAG_FLAG_GLOBAL`; many apps do not. The overlay cannot force a drag or
enumerate capable sources.

A physical-device test matrix is documented. Until it passes, Portal must use
the Share sheet as the reliable Android ingestion path.

### R7: UniFFI

UniFFI 0.32.2 works with the crate. Generated Kotlin compiled and called both
the sync and async pairing spikes against the Windows DLL. The async export
runs the CPU-bound handshake on `spawn_blocking`.

Android runtime loading, JNA packaging, ABI filters, and 16 KB page-size
alignment were not tested.

## Security review

Implemented:

- QR payload version/length/expiry validation.
- 120-second pairing TTL.
- Pairing PSK zeroization on payload drop.
- Noise `XXpsk3` with wrong-PSK rejection and matching handshake hashes.
- SAS derivation from the handshake hash.
- Risky-file and double-extension detection.
- Traversal, absolute-path, reserved-name, and invalid-character rejection.
- Frame-size limit enforcement before buffering.
- No telemetry or network service in the Phase 0 runtime.

Not implemented and required before release:

- OS-keystore-backed key storage and encrypted database fields.
- Binding the QR fields into a handshake prologue.
- Pairing replay cache and single-use enforcement.
- SAS confirmation UI and peer persistence flow.
- Authenticated message envelopes, replay protection, and session rekeying.
- Relay confidentiality and abuse controls.
- OS sandboxing for previewers and received files.
- Revocation and key rotation.
- Update signing and reproducible builds.

The detailed threat model is [THREAT_MODEL.md](THREAT_MODEL.md).

## Deviations and unverified work

- No Android SDK, device, or emulator was available. The Android app was not
  built or run.
- No Android hardware existed, so R1 has no runtime result.
- No interactive Windows drag was possible in this environment.
- The Tauri shell is a scaffold and was not compiled.
- Kotlin/Compose/Gradle app compilation was not attempted.
- The Kotlin JVM test used IntelliJ's bundled Kotlin/JNA artifacts, not Gradle.
- The workspace has no remote; CI is configured but not executed.
- Only aarch64 Android was built; armv7/x86_64 remain unvalidated.
- The relay is a stub.

## Phase 1 entry conditions

1. Keep the Android Share target as the required path. Do not ship overlay-only
   capture or accessibility-based scraping.
2. Implement platform key storage, QR-to-handshake binding, replay protection,
   and SAS confirmation before any multi-device test is treated as secure.
3. Run the documented R1 device matrix and interactive R2 tests before making
   platform capability claims.
4. Add Android packaging checks (JNA ABI, native page size, `jniLibs`) and a
   Windows installer test.
5. Add CI execution on a hosted remote before relying on it.

## Overall decision

**Phase 0 exit: GO to Phase 1, conditional.**

The core, build, and FFI risks are closed for the foundation. The Android drag
hypothesis is not validated, so the product must be designed Share-first. The
remaining platform tests are explicit Phase 1 gates, not hidden assumptions.
