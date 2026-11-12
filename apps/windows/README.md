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
- **Drag gate:** drag files, a link, or text up until the pointer hits the
  very top edge of the screen (the ceiling): a half-circle portal opens under
  the pointer. Drop into it to send to the selected device. Dragging near the
  top without touching the edge, or selecting text, never opens it. Dragging
  below the open portal closes it until the edge is hit again. It is a per-pixel-alpha layered window with
  its own OLE drop target; a low-level mouse hook on a dedicated thread only
  detects that a drag started. `PORTAL_GATE_DEBUG=1` prints a trace.
- **Pop-ups:** received text/links (Copy, Open), file requests (Allow / Deny
  / Always allow from this device), progress for transfers longer than ~1 s,
  and a “Received” card with Show in folder.
- Listens on TCP 47100. Windows Firewall may ask for permission on first run.
- Optional relay: `PORTAL_RELAY=host:port` or `%LOCALAPPDATA%\Portal\relay.txt`.

## Install (runs without opening it)

```powershell
./scripts/install-windows.ps1     # from the repository root
```

Installs to `%LOCALAPPDATA%\Programs\Portal` for the current user (no admin),
adds a Start menu shortcut, and starts Portal at every sign-in hidden in the
tray, so the drag gate and receiving always work without opening the app.
A per-user scheduled task named `Portal` also relaunches it (in the tray)
every 5 minutes if it was closed or crashed; it runs on battery and is never
time-limited. Quit from the tray menu stops it until the next sign-in.
Install a release build (`cargo build --release`): a debug build opens a
console window, and closing that console ends Portal. On this machine, put
`%LOCALAPPDATA%\Tools\mingw64\bin` first on PATH for release builds; an
older `dlltool` elsewhere on PATH fails with "Invalid bfd target".
Even when run without the installer, the first run turns on Start with
Windows (switch it off from the tray menu). Only one Portal runs at a time;
opening it again shows the running one. `scripts/uninstall-windows.ps1`
removes it (`-RemoveData` also deletes pairings).

## Build and run

```powershell
cd apps/windows/src-tauri
cargo run
```

Prerequisites: Rust stable, WebView2 (built into Windows 11), and either the
MSVC Build Tools or a MinGW-w64 with binutils 2.30+ first on `PATH`.

The UI is plain HTML/CSS/JS in `../ui` with a strict CSP and no build step.
All peer-supplied strings are inserted as text, never as markup.

- **Tray:** closing the window hides Portal to the tray; it keeps receiving.
  Tray menu: Open Portal, Pair a phone, Start with Windows, Quit. Start with
  Windows adds a per-user Run entry that launches `--hidden` (tray only) and
  the keep-alive task that launches `--watchdog`. Quit writes a `quit` marker
  in `%LOCALAPPDATA%\Portal` that `--watchdog` launches respect; any other
  launch clears it.

## Not done yet

- Settings UI
- Interactive cross-app and elevated-source (UIPI) drag verification
  ([docs/spikes/R2-windows-drag.md](../../docs/spikes/R2-windows-drag.md))
- Signed installer and code signing (today: `scripts/install-windows.ps1`)
