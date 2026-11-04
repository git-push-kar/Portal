# R2: Windows drag/drop and mouse hook

**Date:** 2026-10-20, updated 2026-11-04
**Environment:** Windows 11 Home Single Language, build 10.0.26200, x86_64
**Toolchain:** rustc 1.99.1, `x86_64-pc-windows-gnu`, MinGW-w64 UCRT
**Status:** Machine-checkable portions PASS, including drop extraction through a
real `IDataObject`. Interactive cross-app and UIPI portions require a human drag;
the harness for them now exists and pumps messages.

## Question

Can Portal register a Windows drop target, parse dragged paths, and observe drag
starts without reading file contents in the background?

## Implementation

`spikes/windows-drag/src/main.rs` has two modes.

**Default (self-test)** — runs unattended and exits:

- initializes OLE with `OleInitialize`,
- creates a hidden window and implements `IDropTarget` via the `windows` crate,
- registers/revokes the drop target with `RegisterDragDrop`/`RevokeDragDrop`,
- builds a synthetic wide-character `CF_HDROP` and reads it with
  `DragQueryFileW`,
- builds a three-entry `CF_HDROP`, wraps it in an in-process `IDataObject`
  (`SyntheticFiles`) whose `GetData` allocates moveable global memory, and runs
  the *production* extraction function over it,
- installs and removes a `WH_MOUSE_LL` hook.

**`--interactive`** — creates a **visible** window and blocks in a real
`GetMessageW`/`TranslateMessage`/`DispatchMessageW` loop:

- registers the drop target on the visible window *before* pumping, which is what
  OLE requires for a drop to be delivered,
- logs `DragEnter`, `DragLeave` and every `Drop` with coordinates, keystate,
  path count, each path and whether it is a file, directory or missing,
- counts `DragOver` events, real vs. injected mouse-hook calls, and drags in/out,
- on `WM_CLOSE` stops the loop without destroying the window first, then
  revokes the drop target, unhooks, destroys the window, and prints a summary.

The drop target never opens, copies or reads dropped file contents; it only calls
`DragQueryFileW` for path strings. Actual paths arrive only from the user's OLE
drop.

The `windows` crate feature list gained `Win32_System_Com_StructuredStorage`
(for `STGMEDIUM`) and `Win32_System_Memory` (for `GlobalAlloc`/`GlobalLock`).

## Result

Self-test, `./target/debug/windows-drag-spike.exe`:

```text
spike=windows-drag
os=windows
mode=self_test
ole_initialize=ok
dropfiles_size=20
dropfiles_head=[14, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 00, 01, 00, 00, 00, 43, 00, 3a, 00]
hdrop_count=1
hdrop_wide=true
hdrop_parsed=C:\Users\Public\portal-spike.txt
drop_object_extract_count=3
drop_object_extract_ordered=true
drop_object_extract_first=C:\Users\Public\portal-spike.txt
drop_object_extract_nohdrop=true
self_test=pass
register_drag_drop=ok
revoke_drag_drop=true
mouse_hook_install=ok
mouse_hook_uninstall=true
hook_calls=0
cross_app_delivery=needs_interactive_mode
elevated_source=needs_interactive_mode
drop_delivery_hint=rerun with --interactive
```

Interactive mode (`--interactive`), window observed through
`Get-Process … MainWindowTitle` and closed with `CloseMainWindow()`:

```text
mode=interactive
ole_initialize=ok
...
self_test=pass
window_title=Portal drag spike - drop files or folders here
interactive_window=ok
register_drag_drop=ok
mouse_hook_install=ok
awaiting_drop=1
dragged_in=0
drag_over_events=0
dragged_out=0
drop_events=0
paths_seen=0
hook_calls=152
hook_injected_calls=0
revoke_drag_drop=true
mouse_hook_uninstall=true
exit=clean
```

`drop_events=0` is expected: no human dragged anything during that run. The
point of the run is that the window stayed alive in the message loop with the
target registered, the low-level hook counted real mouse traffic (152 calls, 0
injected), the window closed on request, and teardown succeeded. In the first
version of the interactive harness `revoke_drag_drop=false` because `WM_CLOSE`
destroyed the window before revocation; `WM_CLOSE` is now deferred.

## Verified

- OLE initialization succeeds.
- `IDropTarget` registration and revocation succeed, on a hidden and a visible
  window.
- A 20-byte `DROPFILES` header with `fWide = TRUE` is parsed correctly.
- `DragQueryFileW` returns the expected absolute path.
- Extraction through a real `IDataObject` returns all three paths, in order, via
  `GetData` → `STGMEDIUM` → `CF_HDROP`, and releasing the medium is clean.
- Extraction with no data object returns no paths instead of crashing.
- A visible window with a registered target pumps messages indefinitely and
  tears down cleanly on close.
- A low-level mouse hook can be installed, counts live mouse events, separates
  injected from real input, and is removed.

## Not verified

These need a person at the keyboard; the harness is now ready for them.

- Delivery of a real drop from Explorer, the desktop, Chrome, or another app.
- Drop of multiple files, and of folders (including whether folders arrive as
  `CF_HDROP` paths or as another format).
- Drag from an elevated process into a non-elevated target (UIPI).
- Shell integration, installer behavior, and auto-start.
- Windows 10 1809/21H2 behavior.

## Manual test procedure

Run from the repository root in a console that stays visible:

```powershell
cargo run -p windows-drag-spike -- --interactive
```

A 620x320 window titled `Portal drag spike - drop files or folders here` opens
and the console prints `awaiting_drop=1`. Keep both visible.

For each case below, drag with the left mouse button and release inside the
window, then read the console. Record one row per case.

1. **Single file from Explorer.** Open `%TEMP%`, create `portal-r2-single.txt`,
   drag it onto the window. Expect `drag_enter=1 … offered_paths=1` followed by
   `drop=received … count=1`, `drop_path=…\portal-r2-single.txt kind=file`, and a
   copy cursor during the drag.
2. **Two files at once.** Select two files, drag both. Expect
   `offered_paths=2`, `count=2`, two `drop_path` lines.
3. **Folder.** Drag a folder. Expect `count=1` and `kind=dir`. Note the format:
   if the console prints `drop_data=no_paths_available`, the source offered
   something other than `CF_HDROP` — record the source app, since that is a
   product-relevant gap.
4. **Desktop shell.** Drag a file from the desktop rather than an Explorer
   window.
5. **Chrome.** Download a file and drag it from the download shelf or the
   downloads page.
6. **Cancel.** Start a drag into the window and release outside it, or press
   Escape. Expect `drag_enter=1`, then `drag_leave=1`, and `drop_events=0`.
7. **UIPI, elevated source.** Run `cargo run` normally, then open Explorer with
   *Run as administrator* and drag a file from that window onto the spike.
   Expect **no** `drop=received` line — a silent refusal is the documented
   expected outcome, not a bug.
8. **UIPI, elevated target.** Close the spike, then launch it from an
   administrator console and repeat case 7. Expect the drop to arrive now. This
   isolates UIPI as the cause in case 7.

Then close the window and copy the summary lines (`dragged_in`, `drop_events`,
`paths_seen`, `hook_calls`, `hook_injected_calls`, `revoke_drag_drop`,
`exit=clean`) as the run record.

Pass criteria: cases 1, 2, 4, 5 deliver paths with correct `kind`; case 3 delivers
a directory path or documents the non-`CF_HDROP` format; case 6 shows leave
without a drop; case 7 delivers nothing and case 8 delivers, or both deliver
(which would mean the UIPI risk is overstated on this build). If any case
delivers zero paths but shows `drop=received`, the `IDataObject` offered a format
other than `CF_HDROP` — that is a protocol input question, not a harness bug.

## Risks

- UIPI may silently block drops from elevated Explorer/admin windows.
- Shell sources are not obliged to render `CF_HDROP`; virtual folders and some
  archives may offer only shell ID lists, which the spike does not read.
- A global mouse hook can be intrusive and may be flagged by security software.
- The hook must never be used as a substitute for drop authorization.
- Packaging an OLE drop target in Tauri requires a native plugin or window
  subclassing; that integration is not built.

## Go/no-go

- Windows OLE drop target as an ingestion path: **GO**.
- Mouse hook as a drag indicator: **conditional go**; it must remain
  observation-only and removable.
- Product claim of cross-app or elevated-source drag: **not approved** until the
  manual procedure above is recorded.
