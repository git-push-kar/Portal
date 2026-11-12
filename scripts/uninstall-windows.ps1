# Removes Portal for the current user. Pairings and received files are kept
# unless -RemoveData is given (identity and pairings in %LOCALAPPDATA%\Portal).
param([switch]$RemoveData)
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Portal'
# Remove the keep-alive task first so it cannot start Portal again.
if (Get-ScheduledTask -TaskName Portal -ErrorAction SilentlyContinue) { Unregister-ScheduledTask -TaskName Portal -Confirm:$false }
Get-Process Portal, portal-desktop -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
& reg.exe delete 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run' /v Portal /f 2>$null | Out-Null
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Portal.lnk') -ErrorAction SilentlyContinue
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
if ($RemoveData) { Remove-Item (Join-Path $env:LOCALAPPDATA 'Portal') -Recurse -Force -ErrorAction SilentlyContinue }
Write-Output 'Portal removed.'
