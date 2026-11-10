# Android app scaffold

The app contains the Share target (the required ingestion path), Android
Keystore-backed device identity, and the Phase 0 drag overlay probe. It builds
with Gradle and has run on an x86_64 API 37 emulator; see
[docs/PHASE_1_STATUS.md](../../docs/PHASE_1_STATUS.md). No physical device
has been tested.

## What is here

- `ShareActivity.kt`, `SharedItem.kt`: Share-sheet target for `SEND` and
  `SEND_MULTIPLE`; reads item metadata only.
- `AndroidKeystoreProtector.kt`: AES-256-GCM key in the Android Keystore that
  wraps the device static key for the Rust core.
- `PortalCore.kt`: opens the device identity under `noBackupFilesDir`.
- `MainActivity.kt`: Compose screen to request overlay/notification permission
  and start/stop the probe.
- `DragProbeService.kt`: foreground service with a right-edge
  `TYPE_APPLICATION_OVERLAY` view and an `OnDragListener`.
- Manifest permissions: `SYSTEM_ALERT_WINDOW`, foreground-service permissions,
  and `POST_NOTIFICATIONS`.

The probe logs only drag actions, MIME types, and whether an item has a URI,
text, or HTML. It does not open or read dropped files.

## Build prerequisites

- JDK 17+
- Android SDK platform 35 and build-tools
- Android NDK 27.2.12479018 (r27c)
- Rust core built for `aarch64-linux-android`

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
