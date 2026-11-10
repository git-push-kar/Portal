# Compatibility and limitations

Portal deliberately exposes platform limitations instead of claiming features
that do not work reliably.

## Windows

- Windows 10 1809+ and Windows 11 are the intended targets. No version has been
  tested in Phase 0.
- Files can be dragged from Explorer and other OLE drag sources when that source
  publishes `CF_HDROP` and uses a global drag operation.
- A low-level mouse hook can observe drag starts, but it cannot silently read
  the dragged files. Portal must wait for the OLE drop event.
- Drags originating from an elevated process toward a non-elevated Portal
  window are subject to Windows UIPI. This has not been tested.
- Shell integration will be packaged and tested in a later phase.

## Android

- Android 10 (API 29) is the minimum supported version.
- `SYSTEM_ALERT_WINDOW` is a special permission granted through system Settings.
  It is not guaranteed, and some OEM builds restrict overlays.
- Cross-app drag events are only delivered when the source app starts a global
  drag. Many apps never do. An overlay target cannot force a source app to use
  drag and drop.
- An overlay cannot enumerate which apps support dragging, cannot read a drag
  until it is dropped on the overlay, and is not a substitute for a Share
  target.
- The Share sheet is the dependable ingestion path. `ShareActivity` accepts
  `SEND` and `SEND_MULTIPLE`; text and link shares were verified on an API 37
  emulator, file/image shares are not yet runtime-tested. The overlay is a
  best-effort bonus.
- Background execution, battery restrictions, and foreground-service rules vary
  by OEM and Android release.
- The app now builds and runs on an x86_64 API 37 emulator (4 KiB pages). The
  overlay probe and 16 KiB-page loading have not been executed on hardware.

## Network paths

- LAN, hotspot, Wi-Fi Direct, WebRTC, relay, and BLE side-channel transports are
  planned. Only interfaces and policy rules exist today.
- Relay mode is not implemented.
- BLE is intended only for small control payloads, not general file transfer.
- No NAT traversal, relay deployment, or throughput claim has been verified.

## Files and content

- Risky file extensions are detected, but a filename is not a security boundary.
  Files are never auto-opened; future previewers must be isolated.
- Path sanitization covers traversal, absolute paths, invalid characters, and
  reserved Windows names. It does not replace OS sandboxing.
- Clipboard sync is planned, not implemented.

## Privacy

Portal does not include telemetry. The relay must not receive file contents,
session keys, or stable user identities. Final relay logging behavior will be
documented and tested when the relay is implemented.
