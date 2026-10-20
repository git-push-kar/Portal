# Windows drag spike

Run from the repository root:

```powershell
cargo build -p windows-drag-spike
.\target\debug\windows-drag-spike.exe
```

The binary exercises:

- `OleInitialize` / `OleUninitialize`,
- creation of a hidden window and `IDropTarget`,
- `RegisterDragDrop` / `RevokeDragDrop`,
- a synthetic wide-character `CF_HDROP` read through `DragQueryFileW`,
- installation and removal of a `WH_MOUSE_LL` hook.

The hook only counts candidate drags. The program does not perform a real
interactive drag, so cross-app delivery and UIPI behavior are reported as
`not_tested`.

Expected output is recorded in
[docs/spikes/R2-windows-drag.md](../../docs/spikes/R2-windows-drag.md).
