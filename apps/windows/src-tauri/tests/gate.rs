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
fn ghost_is_smaller_and_fainter() {
    let (w, h) = (420, 200);
    let ghost = render(w, h, 1.0, 0, 0.0, 210.0);
    let open = render(w, h, 1.0, 1, 0.0, 210.0);
    let sum = |p: &[u8]| p.chunks_exact(4).map(|c| c[3] as u64).sum::<u64>();
    assert!(sum(&ghost) * 2 < sum(&open));
}

#[test]
fn utf16_text_is_read_until_nul() {
    let mut bytes: Vec<u8> = "https://a.b/c".encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.extend([0, 0, 0x41, 0]);
    assert_eq!(utf16_string(&bytes), "https://a.b/c");
}
