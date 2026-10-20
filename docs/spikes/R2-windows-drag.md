# R2: Windows drag/drop and mouse hook

**Date:** 2026-10-20
**Environment:** Windows 11 Home Single Language, build 10.0.26200, x86_64
**Toolchain:** rustc 1.99.1, `x86_64-pc-windows-gnu`, MinGW-w64 UCRT
**Status:** Machine-checkable portions PASS. Interactive cross-app and UIPI
portions NOT TESTED.

## Question

Can Portal register a Windows drop target, parse dragged paths, and observe drag
starts without reading file contents in the background?

## Implementation

`spikes/windows-drag/src/main.rs`:

- initializes OLE with `OleInitialize`,
- creates a hidden window and implements `IDropTarget` via the `windows` crate,
- registers/revokes the drop target with `RegisterDragDrop`/`RevokeDragDrop`,
- builds a synthetic wide-character `CF_HDROP` and reads it with
  `DragQueryFileW`,
- installs and removes a `WH_MOUSE_LL` hook.

The mouse hook only counts candidate drag gestures. It never reads file paths or
contents. Actual paths arrive only from the user's OLE drop.

## Result

```text
spike=windows-drag
os=windows
ole_initialize=ok
dropfiles_size=20
dropfiles_head=[14, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 01, 00, 00, 00, 43, 00, 3a, 00]
hdrop_count=1
hdrop_wide=true
hdrop_parsed=C:\Users\Public\portal-spike.txt
register_drag_drop=ok
revoke_drag_drop=true
mouse_hook_install=ok
mouse_hook_uninstall=true
hook_calls=0
cross_app_delivery=not_tested_requires_interactive_drag
elevated_source=not_tested_requires_uipi_scenario
```

A bug was found and fixed during the spike: the synthetic HDROP copy used the
address of the `Vec` struct instead of its element buffer, producing `"0"` as
the parsed path. Using `wide.as_ptr()` fixed it.

## Verified

- OLE initialization succeeds.
- `IDropTarget` registration and revocation succeed.
- A 20-byte `DROPFILES` header with `fWide = TRUE` is parsed correctly.
- `DragQueryFileW` returns the expected absolute path.
- A low-level mouse hook can be installed and removed.

## Not verified

- Drag from Explorer or another app into the registered target.
- Drop of multiple files and folders.
- Drag from an elevated process into a non-elevated target (UIPI).
- Hook behavior during a real drag, including injected-input filtering.
- Shell integration, installer behavior, and auto-start.
- Windows 10 1809/21H2 behavior.

## Risks

- UIPI may silently block drops from elevated Explorer/admin windows.
- A global mouse hook can be intrusive and may be flagged by security software.
- The hook must never be used as a substitute for drop authorization.
- Packaging an OLE drop target in Tauri requires a native plugin or window
  subclassing; that integration is not built.

## Go/no-go

- Windows OLE drop target as an ingestion path: **GO**.
- Mouse hook as a drag indicator: **conditional go**; it must remain
  observation-only and be removable.
- Product claim of cross-app or elevated-source drag: **not approved** until
  interactive tests pass.
