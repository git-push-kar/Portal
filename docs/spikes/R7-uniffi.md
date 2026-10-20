# R7: UniFFI Kotlin bridge

**Date:** 2026-10-20
**Status:** PASS on Windows JVM and Android aarch64 cross-build. Not run on an
Android device.

## Question

Can the Rust core expose a stable Kotlin API, including async work, and can the
same core be built for Android?

## Rust API

`crates/portal-uniffi/src/lib.rs` exports:

- `coreVersion(): String`
- `pairingSpike(): FfiPairingResult`
- `suspend pairingSpikeAsync(): FfiPairingResult`

`FfiPairingResult` contains `ok`, `sas`, `handshakeHashHex`, `bothFinished`,
`messages`, `elapsedMicros`, and `error`. The async function runs the CPU-bound
Noise handshake on `spawn_blocking`.

## Results

Rust unit tests:

```text
test tests::version_is_exported ... ok
test tests::sync_pairing_spike_completes ... ok
test tests::async_pairing_spike_completes ... ok
test result: ok. 3 passed; 0 failed
```

Kotlin bindings were generated from the debug Windows DLL:

```powershell
cargo run -q -p portal-uniffi --bin uniffi-bindgen -- generate `
  --library target/debug/portal_uniffi.dll --language kotlin `
  --out-dir bindings/kotlin --no-format
```

The generated Kotlin compiled with `kotlinc-jvm 1.7.10` and JNA. A JVM smoke
test executed both sync and async calls:

```text
kotlin_ffi=ok version=0.1.0 sync_sas=357903 async_sas=311141 messages=3
```

Android cross-build (NDK r27c, API 29, release):

```text
libportal_uniffi.so    948528 bytes
```

Built with:

```powershell
$env:ANDROID_NDK_HOME = 'C:\Users\Dell\AppData\Local\Tools\android-ndk-r27c'
./scripts/build-android.ps1
```

This used NDK `clang.exe` as the linker with
`--target=aarch64-linux-android29` and the NDK sysroot.

## Verified

- UniFFI scaffolding compiles with `uniffi 0.32.2`.
- Generated Kotlin bindings compile.
- Sync and `suspend` async calls cross the native boundary successfully.
- A Noise handshake completes through the generated Kotlin API.
- The core and UniFFI `cdylib` cross-compile for Android aarch64.

## Not verified

- Loading `libportal_uniffi.so` inside an Android app.
- Android JNA packaging (ABI filters, `jniLibs`, 16 KB page-size alignment).
- Android Keystore-backed key storage, which does not exist yet.
- armv7 and x86_64 Android builds (targets installed; only aarch64 was built).
- Kotlin 2.x, Gradle AGP, and Compose compilation.
- Long-running async work and cancellation semantics on Android.

## Notes

- The generated bindings are **not committed**; regenerate with
  `scripts/generate-bindings.ps1`.
- The local JVM test used the Kotlin/JNA copies bundled with IntelliJ IDEA,
  not a Gradle-resolved dependency set.
- The async test currently validates completion, not cancellation or
  backpressure.

## Go/no-go

**GO** for UniFFI as the Android bridge. Android packaging and device execution
remain Phase 1 gates.
