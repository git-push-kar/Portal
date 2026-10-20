$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$ndk = $env:ANDROID_NDK_HOME
if (-not $ndk) { $ndk = $env:ANDROID_NDK_ROOT }
if (-not $ndk) { throw 'Set ANDROID_NDK_HOME to an Android NDK r27+ directory' }

$toolchain = Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64'
$clang = Join-Path $toolchain 'bin/clang.exe'
$sysroot = Join-Path $toolchain 'sysroot'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $clang
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS = "-C link-arg=--target=aarch64-linux-android29 -C link-arg=--sysroot=$sysroot"
$env:CC_aarch64_linux_android = $clang
$env:AR_aarch64_linux_android = Join-Path $toolchain 'bin/llvm-ar.exe'

Push-Location $root
try {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    cargo build -p portal-core -p portal-uniffi --target aarch64-linux-android --release 2>&1 | Out-Host
    $code = $LASTEXITCODE
    $ErrorActionPreference = $previous
    if ($code -ne 0) { throw "cargo build failed with exit code $code" }
} finally {
    Pop-Location
}

