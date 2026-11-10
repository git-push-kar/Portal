# UniFFI Kotlin JVM smoke test

This spike validates the generated Kotlin bindings against the Windows
`portal_uniffi.dll` without building an Android app.

## Generate and build

From the repository root:

```powershell
./scripts/generate-bindings.ps1
cargo build -p portal-uniffi
```

The local Phase 0 run used the Kotlin compiler and JNA bundled with IntelliJ
IDEA, because no Gradle/Maven Kotlin dependency set was installed:

```powershell
$ij = 'C:\Program Files\JetBrains\IntelliJ IDEA Educational Edition 2022.2.2'
$kc = "$ij\plugins\Kotlin\kotlinc\bin\kotlinc.bat"
$lib = "$ij\plugins\Kotlin\kotlinc\lib"
# JNA 5.12+ is required once the bindings export objects (they use
# com.sun.jna.internal.Cleaner). IntelliJ 2022.2 bundles an older JNA; the
# Android SDK cmdline-tools ship 5.14.
$jna = "$env:LOCALAPPDATA\Android\Sdk\cmdline-tools\latest\lib\external\net\java\dev\jna\jna\5.14.0\jna-5.14.0.jar"
$jdk = 'C:\Program Files\Eclipse Adoptium\jdk-21.0.11.10-hotspot'
$out = 'spikes\uniffi-kotlin\out'
New-Item -ItemType Directory -Force $out | Out-Null

& $kc `
  'spikes\uniffi-kotlin\SpikeMain.kt' `
  'spikes\uniffi-kotlin\PairingMain.kt' `
  'bindings\kotlin\uniffi\portal_uniffi\portal_uniffi.kt' `
  -cp "$jna;$lib\kotlinx-coroutines-core-jvm.jar;$lib\kotlin-stdlib.jar" `
  -d $out -jdk-home $jdk -jvm-target 17
```

If `scripts/generate-bindings.ps1` fails to link `uniffi-bindgen` under
PowerShell's MinGW, run the same `cargo build` / `cargo run --bin
uniffi-bindgen` steps from Git Bash.

## Run

```powershell
$env:Path = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\bin;C:\Users\Dell\AppData\Local\Tools\mingw64\bin;$env:Path"

java "-Djna.library.path=$PWD\target\debug" `
  -cp "$out;$jna;$lib\kotlinx-coroutines-core-jvm.jar;$lib\kotlin-stdlib.jar" `
  SpikeMainKt

java "-Djna.library.path=$PWD\target\debug" `
  -cp "$out;$jna;$lib\kotlinx-coroutines-core-jvm.jar;$lib\kotlin-stdlib.jar" `
  PairingMainKt
```

Expected:

```text
kotlin_ffi=ok version=0.1.0 sync_sas=... async_sas=... messages=3
kotlin_pairing=ok sas=... callbacks=2 replay_rejected=true qr_reuse_rejected=true
```

`PairingMain.kt` implements `FfiSecretProtector` in Kotlin (AES-GCM with the
same blob layout as `AndroidKeystoreProtector`), so it also proves that Rust
can call back into Kotlin and that Kotlin errors return as typed
`FfiException`s.

The exact result is recorded in
[docs/spikes/R7-uniffi.md](../../docs/spikes/R7-uniffi.md). Generated bindings
and `out/` are not committed.
