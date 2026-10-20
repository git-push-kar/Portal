# Android app scaffold

Phase 0 contains a permission-gated drag overlay probe and no product UI.
The app has **not** been built or run because the Phase 0 environment had no
Android SDK, emulator, or device.

## What is here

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
New-Item -ItemType Directory -Force app/src/main/jniLibs/arm64-v8a
Copy-Item ../../target/aarch64-linux-android/release/libportal_uniffi.so app/src/main/jniLibs/arm64-v8a/
```

Set `sdk.dir` in `local.properties` (not committed), then:

```powershell
./gradlew :app:assembleDebug
```

The Gradle wrapper is pinned to Gradle 8.11.1. Dependency downloads and the APK
build have not been verified in this environment.

## Manual R1 test

See [docs/spikes/R1-android-drag.md](../../docs/spikes/R1-android-drag.md).
Record results before changing the compatibility claims.
