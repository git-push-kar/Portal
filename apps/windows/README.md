# Portal for Windows

A Tauri 2 app around the shared Rust node.

- Identity and peers: `%LOCALAPPDATA%\Portal`, wrapped with DPAPI.
- Received files: `%USERPROFILE%\Downloads\Portal`. Nothing is opened
  automatically; the activity feed offers **Show in folder** only, and links
  open in the browser only on a click.
- **Pair a phone** shows a single-use QR (`portal://pair/…`) for 120 seconds,
  then the 6-digit code to compare.
- Drop files or folders anywhere on the window to send them to the selected
  device (Tauri's native OLE drop target). Text and links go through the
  compose box.
- Listens on TCP 47100. Windows Firewall may ask for permission on first run.
- Optional relay: `PORTAL_RELAY=host:port` or `%LOCALAPPDATA%\Portal\relay.txt`.

## Build and run

```powershell
cd apps/windows/src-tauri
cargo run
```

Prerequisites: Rust stable, WebView2 (built into Windows 11), and either the
MSVC Build Tools or a MinGW-w64 with binutils 2.30+ first on `PATH`.

The UI is plain HTML/CSS/JS in `../ui` with a strict CSP and no build step.
All peer-supplied strings are inserted as text, never as markup.

## Not done yet

- Tray icon, notifications, start-on-login, settings UI
- Interactive cross-app and elevated-source (UIPI) drag verification
  ([docs/spikes/R2-windows-drag.md](../../docs/spikes/R2-windows-drag.md))
- Installer and code signing
