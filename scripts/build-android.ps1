$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$ndk = $env:ANDROID_NDK_HOME
if (-not $ndk) { $ndk = $env:ANDROID_NDK_ROOT }
if (-not $ndk) { throw 'Set ANDROID_NDK_HOME to an Android NDK r27+ directory' }

$api = 29
$maxPageSize = 16384
$toolchain = Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64'
$clang = Join-Path $toolchain 'bin/clang.exe'
$ar = Join-Path $toolchain 'bin/llvm-ar.exe'
$readelf = Join-Path $toolchain 'bin/llvm-readelf.exe'
$sysroot = Join-Path $toolchain 'sysroot'

$targets = $args
if (-not $targets -or $targets.Count -eq 0) {
    # arm64 for devices, x86_64 for the emulator.
    $targets = @('aarch64-linux-android', 'x86_64-linux-android')
}

Push-Location $root
try {
    foreach ($target in $targets) {
        $upper = ($target -replace '-', '_').ToUpperInvariant()
        # NDK r28+ rejects unversioned target triples in C dependencies, and
        # 16 KiB page devices need every PT_LOAD segment aligned to 16 KiB.
        Set-Item "env:CARGO_TARGET_${upper}_LINKER" $clang
        Set-Item "env:CARGO_TARGET_${upper}_RUSTFLAGS" "-C link-arg=--target=$target$api -C link-arg=--sysroot=$sysroot -C link-arg=-Wl,-z,max-page-size=$maxPageSize"
        Set-Item "env:CC_$($target -replace '-', '_')" $clang
        Set-Item "env:CFLAGS_$($target -replace '-', '_')" "--target=$target$api"
        Set-Item "env:AR_$($target -replace '-', '_')" $ar

        Write-Host "building $target (API $api, max-page-size $maxPageSize)"
        $previous = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        cargo build -p portal-core -p portal-uniffi --target $target --release 2>&1 | Out-Host
        $code = $LASTEXITCODE
        $ErrorActionPreference = $previous
        if ($code -ne 0) { throw "cargo build failed with exit code $code" }

        $lib = Join-Path $root "target/$target/release/libportal_uniffi.so"
        if (Test-Path $lib) {
            & $readelf -lW $lib | Select-String -Pattern '^\s+LOAD' | ForEach-Object {
                $align = [Convert]::ToInt64(($_.Line -split '\s+')[-1], 16)
                if ($align -lt $maxPageSize) {
                    throw "$lib uses PT_LOAD alignment $align, below $maxPageSize"
                }
            }
            Write-Host "$lib : 16 KiB page alignment ok"
        }
    }
} finally {
    Pop-Location
}
