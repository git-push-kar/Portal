# Android app scaffold

The Android app pairs with the Windows app, sends through the Share sheet or
“Send files…”, and receives into Downloads/Portal. It has been built and run
on an x86_64 API 37 emulator, including pairing with the Windows app. See
[docs/STATUS.md](../../docs/STATUS.md).

## What is here

- `PortalCore.kt`: runs the shared Rust node (`PortalNode`) and maps its
  events to UI state. Identity lives under `noBackupFilesDir`.
- `AndroidKeystoreProtector.kt`: AES-256-GCM key in the Android Keystore that
  wraps the device key and peer list for the Rust core.
- `MainActivity.kt`: pairing (scan, paste, or `portal://pair` link — which only
  pre-fills), the code check, paired devices, transfers, and the inbox. Opening
  anything is always a tap; risky files are never opened.
- `ShareActivity.kt`, `SharedItem.kt`, `ContentUriSource.kt`: Share target
  for `SEND`/`SEND_MULTIPLE`; content URIs are streamed, never copied first.
- `Downloads.kt`: publishes verified files to `Download/Portal` via MediaStore.
- `PortalService.kt`: foreground service that keeps receiving in the
  background and hosts the gate; notification channels.
- `GateOverlay.kt`, `PortalGateView.kt`, `GateDrop.kt`: the drag gate — a
  1 px overlay that opens into a half-circle portal when any app starts a
  global drag. Works for links and text from apps that use global drags;
  files depend on the source app granting read access to the drop.
- `TransferNotifications.kt`, `RequestDialog.kt`: Allow / Deny / Always allow
  for incoming files, delayed progress, and “Received” notifications.
- `PortalTheme.kt`: the portal colours and the animated `PortalRing`.
- `DragProbeActivity.kt`, `DragProbeService.kt`: the Phase 0 overlay probe,
  plus a drag test source and a gate preview.

QR scanning uses the Google Play services code scanner (no camera
permission). Devices without Play services can paste the code.

## Build prerequisites

- JDK 17+
- Android SDK platform 35 and build-tools
- Android NDK 27.2.12479018 (r27c) (NDK 30 also works)
- Rust core built for `aarch64-linux-android` and `x86_64-linux-android`

Generate UniFFI bindings from the repository root:

```powershell
./scripts/generate-bindings.ps1
```

Build and copy the native library:

```powershell
$env:ANDROID_NDK_HOME = 'C:\path\to\android-ndk-r27c'
./scripts/build-android.ps1
New-Item -ItemType Directory -Force app/src/main/jniLibs/arm64-v8a, app/src/main/jniLibs/x86_64
Copy-Item ../../target/aarch64-linux-android/release/libportal_uniffi.so app/src/main/jniLibs/arm64-v8a/
Copy-Item ../../target/x86_64-linux-android/release/libportal_uniffi.so app/src/main/jniLibs/x86_64/
```

Check the packaged libraries (Git Bash, with the NDK `llvm-readelf` or
`readelf` on `PATH`):

```bash
scripts/check-android-package.sh --jniLibs
```

Set `sdk.dir` in `local.properties` (not committed), then:

```powershell
./gradlew :app:assembleDebug
```

The Gradle wrapper is pinned to Gradle 8.11.1. `assembleDebug` succeeds with
JDK 21 and AGP 8.7.3.

## Manual R1 test

See [docs/spikes/R1-android-drag.md](../../docs/spikes/R1-android-drag.md).
Record results before changing the compatibility claims.
