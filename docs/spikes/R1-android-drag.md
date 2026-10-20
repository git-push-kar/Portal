# R1: Android cross-app drag overlay

**Date:** 2026-10-20
**Status:** NOT EXECUTED on Android hardware. Source probe only.
**Decision:** Do not use the overlay as Portal's primary Android ingestion path.
Implement a Share-target path; keep the overlay as a best-effort bonus.

## Question

Can an always-on-top Android overlay receive files dragged from arbitrary apps,
so Portal can act as a laptop drop target?

## What was built

`apps/android/app/src/main/java/dev/portal/app/DragProbeService.kt` provides:

- a foreground service (`connectedDevice` type),
- a `TYPE_APPLICATION_OVERLAY` window on the right edge,
- a `View.OnDragListener` that logs `ACTION_DRAG_STARTED`, `ENTERED`, `EXITED`,
  `DROP`, and `ENDED`,
- metadata-only inspection of `ClipData` items (URI/text). It does not open or
  read file contents.

`MainActivity.kt` requests overlay permission and starts/stops the service.

The app was not built or installed. No Android SDK, emulator, or physical device
was available in the Phase 0 environment.

## Static analysis

- Android's drag-and-drop framework only shares a drag with other windows when
  the source starts it with `DRAG_FLAG_GLOBAL`. Many apps use non-global drags or
  no drag at all.
- An overlay can accept a drop if it has a visible window and the system routes
  the global drag to it. It cannot make a source app begin a drag.
- The overlay cannot enumerate which apps support dragging, inspect a drag
  before it enters, or retrieve content if the source never offers it.
- `SYSTEM_ALERT_WINDOW` is a special permission. Some OEMs and managed devices
  restrict or silently revoke it.
- An edge overlay can interfere with system gestures and normal touch input; it
  must be easy to dismiss and must not be used for sensitive confirmation UI.
- There is no accessibility-service fallback. Using accessibility to scrape
  other apps would violate the product's security posture and is out of scope.

## Required physical-device test

Before claiming support, test at least Android 10, 13, and 14+ on:

1. Google Files / Downloads dragging a file to the edge overlay.
2. Google Photos dragging an image.
3. Chrome dragging a link or image.
4. Samsung My Files and a Samsung launcher (OEM behavior).
5. Split-screen and freeform/windowed mode.
6. Overlay permission denied, revoked while running, and battery-restricted.
7. Drag from an app in work profile / secure folder, if available.

Capture `adb logcat` for the probe and record: source app, Android version, drag
started, drop received, `ClipData` MIME types, and whether URI permission could
be read after drop.

## Result

No runtime evidence. The hypothesis "arbitrary apps can be dragged to an
overlay" is **not proven** and is expected to fail for many apps.

## Fallback

The Android Share sheet (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`) is the reliable
path. Windows-to-Android transfers can be pushed by Portal itself. Android-to-
Windows transfers will use Share plus explicit "Send to Portal" actions from
supported apps. The overlay remains an optional convenience for apps that
support global drag.

## Go/no-go

- Overlay as sole ingestion mechanism: **NO-GO**.
- Overlay as best-effort enhancement: **conditional go**, pending device tests.
- Share target as primary Android ingestion: **GO** for Phase 1 design.
