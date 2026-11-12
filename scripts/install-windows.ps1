# Installs Portal for the current user (no admin rights needed):
#   - copies Portal to %LOCALAPPDATA%\Programs\Portal
#   - adds a Start menu shortcut
#   - starts Portal at sign-in, hidden in the tray, so the portal gate is
#     always available without opening the app
#   - starts it now; on that start Portal adds its keep-alive scheduled task
#     ("Portal"), which relaunches it every few minutes if it was closed
#     or crashed (Quit from the tray menu is respected until next sign-in)
# Pairings and keys live in %LOCALAPPDATA%\Portal and are kept.
param([string]$Source = "")
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Source) {
    $release = Join-Path $root 'apps\windows\src-tauri\target\release\portal-desktop.exe'
    $debug = Join-Path $root 'apps\windows\src-tauri\target\debug\portal-desktop.exe'
    $Source = if (Test-Path $release) { $release } elseif (Test-Path $debug) { $debug } else { throw 'Build the Windows app first (cargo build in apps\windows\src-tauri).' }
}
$srcDir = Split-Path -Parent $Source
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Portal'
$exe = Join-Path $dest 'Portal.exe'

# Stop a running copy so its files can be replaced (pause the keep-alive
# task first so it does not start the old copy again meanwhile).
if (Get-ScheduledTask -TaskName Portal -ErrorAction SilentlyContinue) { Unregister-ScheduledTask -TaskName Portal -Confirm:$false }
Get-Process portal-desktop, Portal -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and ($_.Path -like "$dest*" -or $_.Path -like "*portal-desktop.exe") } |
    Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500

New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item $Source $exe -Force
$loader = Join-Path $srcDir 'WebView2Loader.dll'
if (Test-Path $loader) { Copy-Item $loader (Join-Path $dest 'WebView2Loader.dll') -Force }

# Start menu shortcut.
$programs = [Environment]::GetFolderPath('Programs')
$shell = New-Object -ComObject WScript.Shell
$lnk = $shell.CreateShortcut((Join-Path $programs 'Portal.lnk'))
$lnk.TargetPath = $exe
$lnk.WorkingDirectory = $dest
$lnk.Description = 'Portal: send files, links, and text between your PC and phone'
$lnk.Save()

# Start at sign-in, hidden in the tray (same entry the tray menu toggles).
& reg.exe add 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run' /v Portal /t REG_SZ /d "`"$exe`" --hidden" /f | Out-Null
# The app must not re-decide on its first run from the new location.
New-Item -ItemType Directory -Force -Path (Join-Path $env:LOCALAPPDATA 'Portal') | Out-Null
Set-Content -Path (Join-Path $env:LOCALAPPDATA 'Portal\autostart-initialized') -Value '1'

Start-Process -FilePath $exe -ArgumentList '--hidden' -WorkingDirectory $dest
Write-Output "Portal installed to $dest and running in the tray. It starts automatically when you sign in."
