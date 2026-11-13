//! Gate rendering and parsing (needs the app manifest; see build.rs).

use portal_desktop_lib::gate::{render, utf16_string, BAND_ALPHA};


#[test]
fn portal_follows_the_pointer_and_the_band_catches_drops() {
    let (w, h) = (1600, 200);
    let px = render(w, h, 1.0, 1, 0.25, 1100.0);
    let at = |x: i32, y: i32| px[((y * w + x) * 4 + 3) as usize];
    assert_eq!(at(1100, 5), 255, "mouth is under the pointer");
    assert_eq!(at(800, 5), BAND_ALPHA, "middle of the band is not the portal");
    // Corners: invisible, yet hit-testable so the app below never gets the drop.
    assert_eq!(at(2, h - 2), BAND_ALPHA);
    assert_eq!(at(w - 2, h - 2), BAND_ALPHA);
    // Pointer at the very edge: the portal is pulled fully on screen.
    let edge = render(w, h, 1.0, 1, 0.0, 0.0);
    assert_eq!(edge[((5 * w + 176) * 4 + 3) as usize], 255);
    // Premultiplied: no channel exceeds alpha.
    for c in px.chunks_exact(4) {
        assert!(c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3]);
    }
}

#[test]
fn armed_band_draws_nothing_visible() {
    // A plain mouse drag (e.g. selecting text) only arms the band: every
    // pixel stays at the invisible hit-test alpha, so no portal appears.
    let px = render(1600, 200, 1.0, 0, 0.3, 800.0);
    assert!(px.chunks_exact(4).all(|c| c == [0, 0, 0, BAND_ALPHA]));
}

#[test]
fn utf16_text_is_read_until_nul() {
    let mut bytes: Vec<u8> = "https://a.b/c".encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.extend([0, 0, 0x41, 0]);
    assert_eq!(utf16_string(&bytes), "https://a.b/c");
}

#[test]
fn armed_gate_is_only_the_ceiling_strip() {
    use portal_desktop_lib::gate::{gate_height, CEILING_PX};
    // Armed: only pushing against the top edge of the screen reaches it.
    assert_eq!(gate_height(true, 1.0), CEILING_PX);
    assert_eq!(gate_height(true, 2.0), CEILING_PX);
    assert!(CEILING_PX <= 2);
    // Open: the portal and its glow under the pointer.
    assert_eq!(gate_height(false, 1.0), 170);
    assert_eq!(gate_height(false, 2.0), 340);
}

#[test]
fn keepalive_task_never_stops_portal() {
    use portal_desktop_lib::tray::{background_launch, keepalive_task_xml, WATCHDOG_FLAG};
    let xml = keepalive_task_xml(r"C:\Apps & Co\Portal.exe", r"PC\me");
    // Runs Portal in the tray, for this user only, at sign-in and every 5 min.
    assert!(xml.contains(r"<Command>C:\Apps &amp; Co\Portal.exe</Command>"));
    assert!(xml.contains(&format!("<Arguments>{WATCHDOG_FLAG}</Arguments>")));
    assert!(xml.contains(r"<UserId>PC\me</UserId>"));
    assert_eq!(xml.matches("<Interval>PT5M</Interval>").count(), 2);
    // Repeats start now, not only after the next sign-in.
    assert!(xml.contains("<TimeTrigger>"));
    // A laptop on battery, or a long uptime, must not stop it.
    assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
    assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
    assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    assert!(xml.contains("<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"));
    // Relaunches stay in the tray.
    assert!(background_launch(&[String::from("x"), WATCHDOG_FLAG.into()]));
    assert!(!background_launch(&[String::from("x")]));
}

#[test]
fn open_portal_closes_once_the_pointer_drops_below_it() {
    use portal_desktop_lib::gate::{keeps_open, PORTAL_RADIUS};
    assert!(keeps_open(0, 1.0));
    assert!(keeps_open(PORTAL_RADIUS as i32, 1.0));
    assert!(!keeps_open(PORTAL_RADIUS as i32 + 1, 1.0));
    assert!(!keeps_open(160, 1.0));
    // Scales with DPI.
    assert!(keeps_open(200, 2.0));
    assert!(!keeps_open(250, 2.0));
}

#[test]
fn portal_springs_open_from_nothing() {
    use portal_desktop_lib::gate::{open_spring, render_frame};
    // Starts closed, overshoots a little, settles fully open.
    assert!(open_spring(0.0) < 0.05);
    assert!((open_spring(10_000.0) - 1.0).abs() < 1e-6);
    let peak = (0..400).map(|ms| open_spring(ms as f32)).fold(0.0f32, f32::max);
    assert!(peak > 1.0 && peak < 1.03, "barely visible overshoot, got {peak}");
    // Mid-spring the portal is smaller, and the band still catches drops.
    let (w, h) = (1600, 200);
    let alpha = |px: &[u8], x: i32, y: i32| px[((y * w + x) * 4 + 3) as usize];
    let small = render_frame(w, h, 1.0, 1, 0.0, 800.0, 0.4);
    assert_eq!(alpha(&small, 800, 100), BAND_ALPHA, "below the small portal");
    assert!(alpha(&small, 800, 5) > BAND_ALPHA);
    let closed = render_frame(w, h, 1.0, 1, 0.0, 800.0, 0.0);
    assert!(closed.chunks_exact(4).all(|c| c == [0, 0, 0, BAND_ALPHA]));
    // The spring overshoot and the "sent" flash both fit inside the window.
    for (mode, grow) in [(1, peak), (2, 1.0)] {
        let px = render_frame(w, 170, 1.0, mode, 0.25, 800.0, grow);
        assert!((0..w).all(|x| alpha(&px, x, 169) == BAND_ALPHA), "mode {mode} is clipped");
    }
}

#[test]
fn result_colours_fade_in_from_the_open_portal() {
    use portal_desktop_lib::gate::{render_blend, render_frame};
    let (w, h) = (800, 170);
    let open = render_frame(w, h, 1.0, 1, 0.25, 400.0, 1.0);
    let sent = render_frame(w, h, 1.0, 2, 0.25, 400.0, 1.0);
    // The ends of the fade are exactly the two looks.
    assert_eq!(render_blend(w, h, 1.0, 1, 2, 0.0, 0.25, 400.0, 1.0), open);
    assert_eq!(render_blend(w, h, 1.0, 1, 2, 1.0, 0.25, 400.0, 1.0), sent);
    // Half-way is neither, and still premultiplied.
    let half = render_blend(w, h, 1.0, 1, 2, 0.5, 0.25, 400.0, 1.0);
    assert!(half != open && half != sent);
    assert!(half.chunks_exact(4).all(|c| c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3]));
}
