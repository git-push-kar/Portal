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
$jna = "$ij\lib\jna.jar"
$out = 'spikes\uniffi-kotlin\out'
New-Item -ItemType Directory -Force $out | Out-Null

& $kc `
  'spikes\uniffi-kotlin\SpikeMain.kt' `
  'bindings\kotlin\uniffi\portal_uniffi\portal_uniffi.kt' `
  -cp "$jna;$lib\kotlinx-coroutines-core-jvm.jar;$lib\kotlin-stdlib.jar" `
  -d $out
```

## Run

```powershell
$env:Path = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\bin;C:\Users\Dell\AppData\Local\Tools\mingw64\bin;$env:Path"

java "-Djna.library.path=$PWD\target\debug" `
  -cp "$out;$jna;$lib\kotlinx-coroutines-core-jvm.jar;$lib\kotlin-stdlib.jar" `
  SpikeMainKt
```

Expected:

```text
kotlin_ffi=ok version=0.1.0 sync_sas=... async_sas=... messages=3
```

The exact result is recorded in
[docs/spikes/R7-uniffi.md](../../docs/spikes/R7-uniffi.md). Generated bindings
and `out/` are not committed.
