$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'bindings/kotlin'

function Invoke-Cargo {
    param([string[]]$CargoArgs)
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & cargo @CargoArgs 2>&1 | Out-Host
    $code = $LASTEXITCODE
    $ErrorActionPreference = $previous
    if ($code -ne 0) { throw "cargo failed with exit code $code" }
}

Push-Location $root
try {
    Invoke-Cargo @('build', '-p', 'portal-uniffi')
    $library = Join-Path $root 'target/debug/portal_uniffi.dll'
    if (-not (Test-Path $library)) {
        throw "Expected UniFFI library at $library"
    }
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    Invoke-Cargo @(
        'run', '-q', '-p', 'portal-uniffi', '--bin', 'uniffi-bindgen', '--',
        'generate', '--library', $library, '--language', 'kotlin',
        '--out-dir', $out, '--no-format'
    )
    Write-Output "Kotlin bindings written to $out"
} finally {
    Pop-Location
}
