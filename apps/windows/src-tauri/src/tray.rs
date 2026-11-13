//! Tray icon, close-to-tray, and "Start with Windows".
//!
//! Portal keeps receiving while its window is closed: closing hides the
//! window, and the tray icon brings it back. "Start with Windows" (no admin
//! rights needed) sets up two things:
//! - a per-user Run entry that starts Portal hidden in the tray at sign-in;
//! - a per-user scheduled task that also starts it at sign-in and then every
//!   few minutes, so Portal comes back by itself if it crashes or its process
//!   is ended. A copy already running makes these launches no-ops.
//!
//! "Quit Portal" stops it until the next sign-in or until it is opened again;
//! the scheduled task's relaunches respect that.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Portal";
const TASK_NAME: &str = "Portal";
/// Command-line flag used by the Run entry: start in the tray.
pub const HIDDEN_FLAG: &str = "--hidden";
/// Flag used by the scheduled task's relaunches: start in the tray, unless
/// the user quit Portal.
pub const WATCHDOG_FLAG: &str = "--watchdog";
/// File in the data directory that marks "the user quit Portal".
pub const QUIT_MARKER: &str = "quit";

/// True when this launch must not show the main window.
pub fn background_launch(args: &[String]) -> bool {
    args.iter().any(|a| a == HIDDEN_FLAG || a == WATCHDOG_FLAG)
}

fn data_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Portal"))
}

/// Called first thing at launch. A keep-alive relaunch after the user quit
/// does nothing; any other launch (sign-in, Start menu) clears the quit.
/// Returns false when this process should exit straight away.
pub fn should_start(args: &[String]) -> bool {
    let Some(marker) = data_dir().map(|d| d.join(QUIT_MARKER)) else {
        return true;
    };
    if args.iter().any(|a| a == WATCHDOG_FLAG) {
        return !marker.exists();
    }
    let _ = std::fs::remove_file(marker);
    true
}

/// Keeps the main window inside the screen's work area. On a small or
/// highly scaled screen the default size would push the bottom of the
/// window, and the controls there, under the taskbar or off the screen.
pub fn fit_to_screen(window: &tauri::WebviewWindow) {
    let (Ok(Some(monitor)), Ok(outer), Ok(inner), Ok(pos)) = (
        window.current_monitor(),
        window.outer_size(),
        window.inner_size(),
        window.outer_position(),
    ) else {
        return;
    };
    let area = monitor.work_area();
    let (ax, ay) = (area.position.x, area.position.y);
    let (aw, ah) = (area.size.width as i32, area.size.height as i32);
    let (ow, oh) = (outer.width as i32, outer.height as i32);
    let (w, h) = (ow.min(aw), oh.min(ah));
    if (w, h) != (ow, oh) {
        // set_size is the inner size: take the frame off.
        let frame_w = ow - inner.width as i32;
        let frame_h = oh - inner.height as i32;
        let size = tauri::PhysicalSize::new((w - frame_w).max(1) as u32, (h - frame_h).max(1) as u32);
        let _ = window.set_size(size);
    }
    let x = pos.x.clamp(ax, (ax + aw - w).max(ax));
    let y = pos.y.clamp(ay, (ay + ah - h).max(ay));
    if (x, y) != (pos.x, pos.y) {
        let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        fit_to_screen(&window);
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit("portal-visibility", true);
    }
}

/// Hides the main window to the tray and tells its page to stop animating:
/// a hidden WebView2 keeps drawing CSS animations, which costs real CPU
/// (and battery) while Portal waits in the tray.
pub fn hide_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
        let _ = window.emit("portal-visibility", false);
    }
}

fn run_hidden(program: &str, args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
}

fn reg(args: &[&str]) -> bool {
    run_hidden("reg.exe", args).is_some_and(|o| o.status.success())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Task Scheduler definition for the keep-alive task: at this user's sign-in,
/// then every 5 minutes, start Portal in the tray. The time trigger keeps
/// the 5-minute checks going from the moment the task is created; a sign-in
/// trigger alone would only start repeating at the next sign-in. It runs on battery, is
/// never stopped for running long, and never starts a second copy.
pub fn keepalive_task_xml(exe: &str, user: &str) -> String {
    let exe = xml_escape(exe);
    let user = xml_escape(user);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Keeps Portal running in the tray so the drag portal and receiving work without opening the app.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
      <Delay>PT30S</Delay>
      <Repetition>
        <Interval>PT5M</Interval>
        <StopAtDurationEnd>false</StopAtDurationEnd>
      </Repetition>
    </LogonTrigger>
    <TimeTrigger>
      <Enabled>true</Enabled>
      <StartBoundary>2020-01-01T00:00:00</StartBoundary>
      <Repetition>
        <Interval>PT5M</Interval>
        <StopAtDurationEnd>false</StopAtDurationEnd>
      </Repetition>
    </TimeTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>{WATCHDOG_FLAG}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn current_user() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
        _ => user,
    }
}

/// Creates or replaces the keep-alive task for `exe`.
fn install_keepalive(exe: &std::path::Path) -> bool {
    let xml = keepalive_task_xml(&exe.display().to_string(), &current_user());
    // schtasks reads the definition from a UTF-16 file.
    let file = std::env::temp_dir().join(format!("portal-keepalive-{}.xml", std::process::id()));
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    if std::fs::write(&file, bytes).is_err() {
        return false;
    }
    let path = file.display().to_string();
    let ok = run_hidden("schtasks.exe", &["/create", "/tn", TASK_NAME, "/xml", &path, "/f"])
        .is_some_and(|o| o.status.success());
    let _ = std::fs::remove_file(&file);
    ok
}

fn remove_keepalive() {
    let _ = run_hidden("schtasks.exe", &["/delete", "/tn", TASK_NAME, "/f"]);
}

/// The command line in the Run entry, if any.
fn run_entry() -> Option<String> {
    let out = run_hidden("reg.exe", &["query", RUN_KEY, "/v", RUN_VALUE])?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.lines()
        .find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string()))
}

/// Keeps the keep-alive task in step with the Run entry. Installs from older
/// versions have only the Run entry; this adds the task for them. Only the
/// copy the Run entry points at does this, so a test build run by hand never
/// takes over.
pub fn sync_keepalive() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(entry) = run_entry() else {
        return;
    };
    let exe_text = exe.display().to_string().to_lowercase();
    if entry.to_lowercase().contains(&exe_text) {
        install_keepalive(&exe);
    }
}

pub fn autostart_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", RUN_VALUE])
}

pub fn set_autostart(enabled: bool) -> bool {
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let command = format!("\"{}\" {HIDDEN_FLAG}", exe.display());
        let ok = reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &command, "/f"]);
        install_keepalive(&exe);
        ok
    } else {
        remove_keepalive();
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])
    }
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Portal", true, None::<&str>)?;
    let pair = MenuItem::with_id(app, "pair", "Pair a phone…", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Start with Windows",
        true,
        autostart_enabled(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(
        app,
        "quit",
        "Quit Portal (until next sign-in)",
        true,
        None::<&str>,
    )?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &pair,
            &PredefinedMenuItem::separator(app)?,
            &autostart,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let toggle = autostart.clone();
    let mut builder = TrayIconBuilder::with_id("portal")
        .tooltip("Portal — open to receive")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "pair" => {
                show_main(app);
                let _ = app.emit_to("main", "tray-pair", ());
            }
            "autostart" => {
                let want = !autostart_enabled();
                set_autostart(want);
                let _ = toggle.set_checked(autostart_enabled());
            }
            "quit" => {
                // Keeps the keep-alive task from bringing it straight back.
                if let Some(dir) = data_dir() {
                    let _ = std::fs::write(dir.join(QUIT_MARKER), b"1");
                }
                app.exit(0)
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
