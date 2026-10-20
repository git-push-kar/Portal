# Windows shell

Phase 0 includes a minimal Tauri 2 scaffold and a static placeholder page. It
has **not** been compiled. The workspace excludes `apps/windows/src-tauri`, so
`cargo test --workspace` does not build or validate the Tauri shell.

Prerequisites for a future build:

- WebView2 runtime
- MSVC Build Tools or a compatible GNU toolchain
- Node.js only if the frontend build is added later

```powershell
cd apps/windows/src-tauri
cargo run
```

## Drag and drop

The Tauri window config sets `dragDropEnabled: false` because the planned
Windows integration uses a native OLE `IDropTarget` and Windows shell
integration. That integration is not implemented. The verified behavior is
documented in [docs/spikes/R2-windows-drag.md](../../docs/spikes/R2-windows-drag.md).

Do not claim that the shell supports pairing, transfer, tray behavior, or
Explorer dragging until those paths are built and tested.
