# Portal user guide

Portal moves files, folders, links, text, and images between your Windows PC
and your Android phone. Everything goes directly between your two devices,
end-to-end encrypted. There are no accounts and nothing goes through a cloud
service. An optional relay can connect your devices when they are not on the
same network, and it only ever sees encrypted data.

This guide covers installing, pairing, sending, receiving, and everyday
settings. For build instructions see the [README](../README.md); for the
security design see the [threat model](THREAT_MODEL.md).

---

## Contents

1. [Before you start](#1-before-you-start)
2. [Install on Windows](#2-install-on-windows)
3. [Install on Android](#3-install-on-android)
4. [Pair your phone and PC](#4-pair-your-phone-and-pc)
5. [Send from the PC](#5-send-from-the-pc)
6. [Send from the phone](#6-send-from-the-phone)
7. [Receive](#7-receive)
8. [Paired devices and appearance](#8-paired-devices-and-appearance)
9. [Portal in the background](#9-portal-in-the-background)
10. [Using a relay (different networks)](#10-using-a-relay-different-networks)
11. [Where things are stored](#11-where-things-are-stored)
12. [Privacy and safety](#12-privacy-and-safety)
13. [Troubleshooting](#13-troubleshooting)
14. [Uninstall](#14-uninstall)
15. [Quick reference](#15-quick-reference)

---

## 1. Before you start

You need:

- A Windows 10 or 11 PC. WebView2 is required; it is built into Windows 11.
- An Android phone.
- Both devices on the same Wi-Fi or local network for direct transfers. For
  other networks, see [Using a relay](#10-using-a-relay-different-networks).

Portal is not yet distributed as a signed installer or through the Play
Store. You install the Windows app with a script and the Android app from an
APK (see below).

---

## 2. Install on Windows

1. Build the release version (only needed once per update):

   ```powershell
   cd apps\windows\src-tauri
   cargo build --release
   ```

   Always install a **release** build. A debug build opens a console window,
   and closing that window ends Portal.

2. From the repository root, run the installer:

   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1
   ```

The installer needs no administrator rights. It:

- copies Portal to `%LOCALAPPDATA%\Programs\Portal`;
- adds **Portal** to the Start menu;
- turns on **Start with Windows**, so Portal starts hidden in the system tray
  each time you sign in;
- sets up a keep-alive task that restarts Portal within 5 minutes if it
  crashes or its process is ended;
- starts Portal in the tray right away.

Your pairings are kept when you reinstall or update.

**Firewall:** Portal listens on TCP port 47100. The first time it runs,
Windows Firewall may ask whether to allow it. Allow it on private networks,
or your phone will not be able to reach the PC.

---

## 3. Install on Android

1. Install the Portal APK on your phone (for a local build:
   `apps\android\app\build\outputs\apk\debug\app-debug.apk`).
2. Open Portal once. This starts its background service; after that it keeps
   running on its own, including after a reboot or an app update.
3. When asked, allow **notifications**. Portal uses them to show received
   text and links, to ask before accepting files, and to show progress. If
   you skipped it, tap **Turn on notifications** in the app.
4. Optional, for drag to send: tap **Turn on the portal gate** and allow
   Portal to **appear over other apps** (see
   [Drag to the top of the screen](#drag-to-the-top-of-the-screen)).

---

## 4. Pair your phone and PC

You pair once. After that the two devices recognise each other automatically,
even if their network addresses change.

1. On the PC, open Portal (Start menu, or click the tray icon) and click
   **Pair a phone**. You can also right-click the tray icon and choose
   **Pair a phone…**. A QR code appears. It is valid for **120 seconds** and
   works **once**.
2. On the phone, open Portal and tap **Scan pairing code**, then point the
   camera at the QR code.
   - Can't scan? On the PC click **Can't scan? Copy the code instead**, get
     the code to your phone, and paste it under **…or paste the code**.
3. Both screens now show a **6-digit code**. Compare them.
   - If they match exactly, tap/click **They match** on **both** devices.
   - If they do not match, do not confirm. Cancel and start again. A
     mismatch means something is interfering with the pairing.
4. Both devices show **Paired**. You are ready to send.

You can pair more than one phone with the PC. The PC sends to the device
selected in its **Devices** list.

---

## 5. Send from the PC

### Drag to the top of the screen (the portal)

This works anywhere in Windows, without opening Portal.

1. Start dragging a file, folder, a link from a browser, or selected text.
2. Keep dragging **up until the pointer hits the very top edge of the
   screen**.
3. A glowing half-circle portal opens under the pointer, showing
   **Drop to send to <device>**.
4. Release the mouse inside the portal. It flashes **Sent through the
   portal**, or **Could not send** if something went wrong.

Good to know:

- The portal opens **only** when the pointer touches the top edge. Dragging
  near the top of a window (tabs, address bars) never opens it, and
  selecting text never opens it.
- Once open, the portal follows the pointer left and right. If you drag
  **below the portal**, it closes and the drag goes back to whatever is
  underneath. To reopen it, touch the top edge again.
- Moving or resizing a window never triggers it.
- To use the **right edge** of the screen instead, or both edges, change
  **Screen edge** under [Appearance](#appearance). On the right edge the
  portal opens beside the pointer and follows it up and down; dragging
  left past it closes it.
- Items go to the device selected in the main window's **Devices** list, or
  to your first paired device.

### Drop on the Portal window

Open Portal and drag files or folders anywhere onto its window. The window
shows **Release to send to <device>**; let go to send.

### Type or paste text and links

In the Portal window, type or paste into the **Type or paste text or a
link…** box and click **Send**.

### Send the clipboard

Click **Send clipboard** in the Portal window. Portal sends whatever you last
copied:

- files copied in Explorer are sent as files;
- a copied image (for example a screenshot) is sent as a PNG;
- otherwise, the copied text or link.

---

## 6. Send from the phone

### Share sheet

In any app, tap **Share** and choose **Send with Portal**. Your paired
computers also appear at the top of the share sheet (Direct Share), so you
can send to a specific PC in one tap. This works for photos, videos,
documents, links, and text, one item or many.

### Send files…

In the Portal app, tap **Send files…** and pick one or more files.

### Drag to the top of the screen

With the portal gate turned on:

1. Long-press and drag a link, text, or file in an app that supports
   dragging (for example a browser or a file manager).
2. Drag it to the top of the screen. The portal opens.
3. Drop it into the portal.

Links and text work from any app that uses Android's drag and drop. Files
work only if the app you drag from allows other apps to read the dropped
file; some apps do not.

---

## 7. Receive

### Text and links

A notification (on Windows, a pop-up card at the bottom right of the screen)
shows what arrived, with:

- **Copy**: copies it to the clipboard;
- **Open** / **Open in browser**: for web links only, opens the link in your
  browser. Portal never opens anything without your tap.

### Files

1. Portal first asks: **<device> wants to send N files**, with the file
   names and sizes. Choose:
   - **Allow**: accept this transfer;
   - **Deny**: refuse it;
   - **Always allow from <device>**: accept this one, and future files from
     this device without asking.
2. If the transfer takes more than about a second, a progress card or
   notification appears.
3. When done, you get a **Received** notification:
   - on Windows, with **Show in folder**;
   - on Android, with a preview; tap it to open the file.

Files are saved to:

- **Windows:** `Downloads\Portal` in your user folder;
- **Android:** `Download/Portal`.

An existing file is never overwritten; a new name is chosen instead. Every
file is checked against its fingerprint after transfer, so a corrupted or
tampered file is rejected.

**Unsafe file types** (programs, scripts, installers, and similar) are
marked **Potentially unsafe file type**. Portal always asks before accepting
them, even from a device you set to "Always allow", and never opens them for
you.

### Activity

The **Activity** section in the Windows app, and the inbox and **Transfers**
sections in the Android app, list recent text, links, and files. On Windows,
**Open received files** opens `Downloads\Portal`.

---

## 8. Paired devices and appearance

**Windows**, in the **Devices** list:

- Click a device to make it the target for drops, the portal, and the
  clipboard.
- **Always allow files**: accept files from that device without asking
  (unsafe file types still ask).
- **Forget**: unpair. The button changes to **Forget?**; click it again
  within 3 seconds to confirm. To send again you must pair again.

**Android**, in **Paired**:

- **Always allow files** and **Forget** work the same way.

Forgetting a device on one side does not automatically remove it on the
other; forget it on both if you are getting rid of a device.

### Appearance

**Windows:** click **Appearance** at the top right of the Portal window.
**Android:** tap **Appearance** near the bottom of the home screen.

- **Colour**: one of six themes for the portal, buttons, and pop-ups:
  Indigo dawn (default), Aurora teal, Ember, Orchid dusk, Mono glass, and
  Deep ocean. The same six exist on both devices, so you can match them.
- **Drag gate**: what opens when you drag something to the top of the
  screen.
  - **Portal**: a half circle that opens under your pointer or finger.
  - **Horizon**: a half oval across the whole top edge of the screen.
    You can drop anywhere along it.
- **Screen edge** (Windows only): where the gate waits: **Top** (default),
  **Right**, or **Both**. With both, whichever edge you drag to opens.
- **Preview on the screen** opens the gate for a moment, then
  shows its "sent" colours. On Android this needs the portal gate to be on.

Changes apply immediately and are remembered. Each device keeps its own
choice.

---

## 9. Portal in the background

### Windows

You never need to keep the Portal window open.

- **Closing the window** (the X) hides Portal to the system tray. It keeps
  receiving and the drag portal keeps working.
- **Tray icon**: left-click to open Portal. Right-click for the menu:
  - **Open Portal**
  - **Pair a phone…**
  - **Start with Windows**: on by default. Turn it off to stop Portal
    starting at sign-in; this also removes the keep-alive task.
  - **Quit Portal (until next sign-in)**: stops Portal completely. The
    keep-alive task will not restart it; it starts again at your next
    sign-in, or when you open it from the Start menu.
- **Keep-alive:** a scheduled task named **Portal** checks every 5 minutes
  and restarts Portal if it is not running (for example after a crash). It
  works on battery and never starts a second copy.
- **Only one Portal runs at a time.** Opening Portal again from the Start
  menu just shows the one already running.
- **Battery:** while hidden in the tray Portal uses well under 1% of one CPU
  core; animations stop while the window is hidden or minimized.

### Android

Portal runs a background service, shown as an ongoing notification, so it
can receive while the app is closed. It restarts by itself after a reboot or
an app update, as long as you have opened the app at least once since
installing it.

If your phone stops Portal in the background, set Portal's battery usage to
**Unrestricted** in Android Settings → Apps → Portal → Battery. The exact
wording varies by phone maker.

---

## 10. Using a relay (different networks)

On the same network, devices connect directly. When they cannot reach each
other directly, for example the phone is on mobile data, they can meet
through a relay server that you run. The relay only forwards encrypted data;
it never sees keys, device names, file names, or contents.

1. Run a relay on a machine both devices can reach:

   ```powershell
   cargo run -p portal-relay --release -- --listen 0.0.0.0:47200
   ```

2. Point both devices at it:
   - **Windows:** create `%LOCALAPPDATA%\Portal\relay.txt` containing one
     line, `host:47200`, then quit and reopen Portal. Setting the
     `PORTAL_RELAY=host:47200` environment variable also works.
   - **Android:** in **Relay (optional)**, enter `host:47200` and tap
     **Save relay**.

Portal still prefers a direct connection whenever one is available.

---

## 11. Where things are stored

| What | Windows | Android |
| --- | --- | --- |
| Received files | `%USERPROFILE%\Downloads\Portal` | `Download/Portal` |
| Device identity and pairings | `%LOCALAPPDATA%\Portal`, encrypted with Windows DPAPI | App-private storage, encrypted with an Android Keystore key |
| App | `%LOCALAPPDATA%\Programs\Portal` | Installed app |
| Relay setting | `%LOCALAPPDATA%\Portal\relay.txt` | App settings |
| Appearance | `%LOCALAPPDATA%\Portal\appearance.json` | App settings |

Identity and pairings are never stored unencrypted and are not included in
Android backups.

---

## 12. Privacy and safety

- **No accounts, no cloud, no telemetry.**
- **Pairing** uses a single-use QR code that expires after 120 seconds, plus
  the 6-digit code you confirm on both screens. Always compare the codes.
- **Every transfer is end-to-end encrypted** between your two paired
  devices, on the local network and through a relay alike.
- **Only paired devices** can send to you. Others cannot connect.
- **Files are never opened automatically.** Links open only when you tap
  Open, and only web (http/https) links can be opened.
- **Received file names are cleaned**, so a file cannot be written outside
  the Portal folder or replace one of your files.
- The drag portal reads nothing while you drag. It only reads the item
  when you drop it into the portal.

---

## 13. Troubleshooting

**The portal does not open when I drag to the top (Windows)**
- Make sure the pointer reaches the very top edge of the screen.
- Check Portal is running: look for its icon in the tray (it may be under
  the **^** overflow arrow). If it is not there, open Portal from the Start
  menu.
- If you chose **Quit Portal**, it stays off until you sign in again or
  open it.
- Dragging from an app running as administrator into Portal may be blocked
  by Windows.

**The portal says "Could not send"**
- Check the phone is paired and that Portal on the phone has been opened at
  least once since it was installed.
- Check both devices are on the same network, or that a relay is set up.

**The phone cannot find the PC (or the other way round)**
- Allow Portal through Windows Firewall on private networks (TCP 47100).
- Some guest or public Wi-Fi networks block devices from talking to each
  other. Use a home network, or set up a relay.

**Pairing fails or the codes do not match**
- Generate a fresh QR code. Each code works once, for 120 seconds.
- Do not confirm if the 6-digit codes differ.

**Files dragged on the phone do not arrive**
- Some apps do not let other apps read files dragged out of them. Use
  **Share → Send with Portal** instead.

**No notifications on the phone**
- Tap **Turn on notifications** in Portal, or enable them in Android
  Settings → Apps → Portal → Notifications.

**A console window appears with Portal (Windows)**
- A debug build was installed. Build with `cargo build --release` and run
  the installer again.

---

## 14. Uninstall

**Windows** (from the repository root):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\uninstall-windows.ps1
```

This removes the app, the Start menu shortcut, Start with Windows, and the
keep-alive task. Your pairings are kept, so reinstalling restores them. To
delete pairings and your device identity too, add `-RemoveData`. Received
files in `Downloads\Portal` are never deleted.

**Android:** uninstall Portal like any other app. Received files in
`Download/Portal` stay.

---

## 15. Quick reference

| I want to… | Windows | Android |
| --- | --- | --- |
| Pair | **Pair a phone** → show QR | **Scan pairing code** → confirm 6 digits |
| Send a file | Drag to the top edge, or onto the Portal window | **Share → Send with Portal**, or **Send files…** |
| Send a link or text | Drag to the top edge, or type it and click **Send** | Share it, or drag it to the top |
| Send what I copied | **Send clipboard** | Share it |
| Accept files without asking | **Always allow files** on the device | **Always allow files** on the device |
| Find received files | `Downloads\Portal` / **Show in folder** | `Download/Portal` / tap the notification |
| Hide Portal | Close the window (stays in tray) | Leave the app (service keeps running) |
| Stop Portal | Tray → **Quit Portal (until next sign-in)** | Android Settings → Apps → Portal → Force stop |
| Stop it starting at sign-in | Tray → untick **Start with Windows** | — |
