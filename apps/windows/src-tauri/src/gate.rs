//! The Windows drag gate: a half-circle portal that appears at the top of the
//! screen while anything is being dragged, and sends what is dropped into it.
//!
//! - A low-level mouse hook notices a left-button drag starting anywhere and
//!   arms the gate: an invisible strip only `CEILING_PX` tall along the very
//!   top edge of the screen. It never reads or blocks input; it only posts a
//!   message to the gate window. Window moves/resizes are ignored.
//! - The portal opens only when a real drag hits the ceiling (enters that
//!   strip). It then grows to its full size under the pointer; if the drag
//!   leaves it, it shrinks back to the strip and needs the ceiling again.
//! - The gate is a per-pixel-alpha layered window, so only the portal shape is
//!   hit-testable. It is a real OLE drop target: when a drag carrying files
//!   (CF_HDROP), a link, or text enters it, the portal opens fully; dropping
//!   sends the payload through the node.
//! - Nothing is read from the drag until the user drops on the portal.
//! - Its colours follow the theme chosen in the main window, and it opens
//!   either as a half circle under the pointer ("portal") or as a half oval
//!   spanning the whole top edge ("horizon"); see [`set_style`].
//! - It waits on the top edge, the right edge, or both ([`set_edges`]). Each
//!   edge has its own gate window. Everything is drawn as if hanging from the
//!   top edge; the right-edge gate turns that picture a quarter turn so it
//!   bulges in from the right.
//!
//! Everything here runs on one dedicated STA thread with its own message
//! loop; the rest of the app talks to it by posting messages.

#![allow(clippy::too_many_arguments)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use windows::core::{implement, w, Ref, Result};
use windows::Win32::Foundation::{
    COLORREF, HWND, LPARAM, LRESULT, POINT, POINTL, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    GetDC, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER,
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, CF_HDROP,
    CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetSystemMetrics,
    GetWindowThreadProcessId, KillTimer, PostMessageW, RegisterClassW, SetTimer,
    SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, UpdateLayeredWindow,
    GUITHREADINFO,
    GUI_INMOVESIZE, MSG, MSLLHOOKSTRUCT, SM_CXDRAG, SM_CYDRAG, SW_HIDE, SW_SHOWNOACTIVATE,
    ULW_ALPHA, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

/// What the user dropped into the portal.
#[derive(Debug, Clone)]
pub enum Dropped {
    Files(Vec<PathBuf>),
    Text(String),
}

/// Result of a send, shown on the portal before it closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    Failed,
}

type OnDrop = Arc<dyn Fn(Dropped) + Send + Sync>;

/// Gate diagnostics, enabled with PORTAL_GATE_DEBUG=1.
macro_rules! trace {
    ($($arg:tt)*) => {
        if std::env::var_os("PORTAL_GATE_DEBUG").is_some() {
            eprintln!("gate: {}", format!($($arg)*));
        }
    };
}

const WM_GATE_SHOW: u32 = WM_APP + 1;
const WM_GATE_HIDE: u32 = WM_APP + 2;
const WM_GATE_OUTCOME: u32 = WM_APP + 3;
const WM_GATE_PREVIEW: u32 = WM_APP + 4;
const TIMER_ANIMATE: usize = 1;
const TIMER_CLOSE: usize = 2;
const TIMER_PREVIEW: usize = 3;

/// One gate window per screen edge, indexed by [`Edge`].
static GATE_HWNDS: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
/// The edge whose gate the current drag entered; results show there.
static ACTIVE_EDGE: AtomicU8 = AtomicU8::new(0);
// Mouse-gesture state shared between the hook thread and the gate thread.
static BUTTON_DOWN: AtomicBool = AtomicBool::new(false);
static DRAGGING: AtomicBool = AtomicBool::new(false);
static DOWN_X: AtomicI32 = AtomicI32::new(0);
static DOWN_Y: AtomicI32 = AtomicI32::new(0);
/// Latest pointer position (screen coordinates) while dragging; the portal
/// follows it along its edge.
static CURSOR_X: AtomicI32 = AtomicI32::new(i32::MIN);
static CURSOR_Y: AtomicI32 = AtomicI32::new(i32::MIN);

/// A screen edge a gate can wait on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Top = 0,
    Right = 1,
}

impl Edge {
    const ALL: [Edge; 2] = [Edge::Top, Edge::Right];
}

/// Where the gate waits, in the order the main window lists them.
pub const EDGES: [&str; 3] = ["top", "right", "both"];

/// The edges a setting from [`EDGES`] turns on; unknown names mean the top.
pub fn edges_named(name: &str) -> Vec<Edge> {
    match name {
        "right" => vec![Edge::Right],
        "both" => vec![Edge::Top, Edge::Right],
        _ => vec![Edge::Top],
    }
}

/// Bit per [`Edge`]: which gates arm when a drag starts.
static EDGE_MASK: AtomicU8 = AtomicU8::new(1);

/// Sets the edges the gate waits on (called when the user changes them).
/// A gate on an edge that was just turned off closes on its next drag.
pub fn set_edges(edges: &[Edge]) {
    let mask = edges.iter().fold(0u8, |m, e| m | 1 << *e as u8);
    EDGE_MASK.store(if mask == 0 { 1 } else { mask }, Ordering::Relaxed);
}

fn edge_enabled(edge: Edge) -> bool {
    EDGE_MASK.load(Ordering::Relaxed) & (1 << edge as u8) != 0
}

/// How far `(x, y)` is from `edge` of the monitor `screen`, in pixels
/// (0 on the edge, growing into the screen).
pub fn depth_from_edge(edge: Edge, screen: RECT, x: i32, y: i32) -> i32 {
    match edge {
        Edge::Top => y - screen.top,
        Edge::Right => screen.right - 1 - x,
    }
}

/// Turns a gate drawn hanging from the top edge (`along` wide, `depth` tall,
/// BGRA) a quarter turn clockwise, so it bulges in from the right edge: the
/// result is `depth` wide and `along` tall, and its top edge is on the right.
pub fn turn_to_right(local: &[u8], along: i32, depth: i32) -> Vec<u8> {
    let (along, depth) = (along as usize, depth as usize);
    let mut out = vec![0u8; along * depth * 4];
    for wy in 0..along {
        for wx in 0..depth {
            let src = ((depth - 1 - wx) * along + wy) * 4;
            let dst = (wy * depth + wx) * 4;
            out[dst..dst + 4].copy_from_slice(&local[src..src + 4]);
        }
    }
    out
}
/// Height of the armed strip at the top edge of the screen. The pointer can
/// only reach it by pushing against the ceiling, so dragging near the top of
/// a window never opens the portal.
pub const CEILING_PX: i32 = 2;
/// Radius of the open portal, in 96-DPI pixels.
pub const PORTAL_RADIUS: f32 = 120.0;
/// Height of the open portal window, in 96-DPI pixels: the portal plus its
/// glow (and the slightly larger "sent" flash).
pub const OPEN_HEIGHT: f32 = 170.0;

/// While open, the portal stays open only while the pointer is inside it
/// vertically: dragging below its bottom edge closes it, and it then needs
/// the ceiling again. `y` is measured from the top of the screen.
pub fn keeps_open(y: i32, scale: f32) -> bool {
    (y as f32) <= PORTAL_RADIUS * scale
}

/// Window height for a gate mode: the thin ceiling strip while armed, the
/// full band once the portal is open.
pub fn gate_height(armed: bool, scale: f32) -> i32 {
    if armed {
        CEILING_PX
    } else {
        (OPEN_HEIGHT * scale) as i32
    }
}

/// Alpha of the band outside the portal: invisible, but non-zero so Windows
/// delivers drags anywhere in the band to the gate instead of the app below
/// (for example a browser's address bar).
pub const BAND_ALPHA: u8 = 1;
static LABEL: Mutex<String> = Mutex::new(String::new());

/// Sets the "Drop to send to …" label (called when the target device changes).
pub fn set_label(text: &str) {
    if let Ok(mut l) = LABEL.lock() {
        *l = text.to_string();
    }
}

/// Colour themes, in the order the main window lists them.
pub const THEMES: [&str; 6] = ["indigo", "teal", "ember", "orchid", "mono", "ocean"];
/// Gate shapes: a half circle under the pointer, or a half oval spanning
/// the whole top edge of the screen.
pub const SHAPES: [&str; 2] = ["portal", "horizon"];

/// The shape the gate opens into.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shape {
    #[default]
    Portal,
    Horizon,
}

/// How the gate looks: an index into [`THEMES`] and a shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub theme: u8,
    pub shape: Shape,
}

impl Style {
    /// Builds a style from the names in [`THEMES`] and [`SHAPES`]; unknown
    /// names fall back to the defaults.
    pub fn named(theme: &str, shape: &str) -> Style {
        Style {
            theme: THEMES.iter().position(|t| *t == theme).unwrap_or(0) as u8,
            shape: if shape == "horizon" { Shape::Horizon } else { Shape::Portal },
        }
    }
}

static THEME: AtomicU8 = AtomicU8::new(0);
static SHAPE: AtomicU8 = AtomicU8::new(0);

/// Sets the gate's theme and shape (called when the user changes them).
pub fn set_style(style: Style) {
    THEME.store(style.theme, Ordering::Relaxed);
    SHAPE.store((style.shape == Shape::Horizon) as u8, Ordering::Relaxed);
}

fn current_style() -> Style {
    Style {
        theme: THEME.load(Ordering::Relaxed),
        shape: if SHAPE.load(Ordering::Relaxed) == 1 { Shape::Horizon } else { Shape::Portal },
    }
}

/// Opens the gate for a moment without a drag, then shows the "sent" look,
/// so the user can see the chosen appearance.
pub fn preview() {
    post_to_gate(WM_GATE_PREVIEW);
}

/// Shows the result of the last drop on the portal, then closes it.
pub fn report(outcome: Outcome) {
    let hwnd = GATE_HWNDS[ACTIVE_EDGE.load(Ordering::SeqCst) as usize].load(Ordering::SeqCst);
    if hwnd != 0 {
        let flag = matches!(outcome, Outcome::Sent) as usize;
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd as *mut _)),
                WM_GATE_OUTCOME,
                WPARAM(flag),
                LPARAM(0),
            );
        }
    }
}

/// Starts the gate thread. `on_drop` runs on the gate thread and must return
/// quickly (hand the work to another thread).
pub fn start(on_drop: OnDrop) {
    std::thread::Builder::new()
        .name("portal-gate".into())
        .spawn(move || unsafe {
            if let Err(e) = run(on_drop) {
                eprintln!("portal gate unavailable: {e}");
            }
        })
        .expect("spawn gate thread");
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Hidden,
    /// A mouse drag is happening somewhere. Only an invisible strip along
    /// the ceiling waits: nothing is shown unless real drag-and-drop data is
    /// pushed against the top edge, so selecting text or dragging near the
    /// top of a window never opens the portal.
    Armed,
    /// A drag with something Portal can send is over the portal.
    Open,
    Sent,
    Failed,
}

/// One edge's gate. `width` runs along the edge and `height` into the
/// screen, as if the gate hung from the top edge; [`paint`] turns it for
/// other edges.
struct Gate {
    hwnd: HWND,
    edge: Edge,
    /// The monitor the gate is on (its full area, not the work area).
    screen: RECT,
    mode: Mode,
    phase: f32,
    /// When the portal last opened; drives the spring it opens with.
    opened: std::time::Instant,
    /// The look being left and when; the result colours fade in from it.
    previous: Mode,
    changed: std::time::Instant,
    width: i32,
    height: i32,
    scale: f32,
    on_drop: OnDrop,
}

thread_local! {
    static GATES: RefCell<[Option<Gate>; 2]> = const { RefCell::new([None, None]) };
}

fn with_gate<R>(edge: Edge, f: impl FnOnce(&mut Gate) -> R) -> Option<R> {
    GATES.with(|g| g.borrow_mut()[edge as usize].as_mut().map(f))
}

fn edge_of(hwnd: HWND) -> Option<Edge> {
    Edge::ALL
        .into_iter()
        .find(|e| GATE_HWNDS[*e as usize].load(Ordering::SeqCst) == hwnd.0 as isize)
}

unsafe fn run(on_drop: OnDrop) -> Result<()> {
    OleInitialize(None)?;
    let instance = GetModuleHandleW(None)?;
    let class = w!("PortalGate");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: class,
        ..Default::default()
    };
    RegisterClassW(&wc);
    for edge in Edge::ALL {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Portal gate"),
            WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        GATE_HWNDS[edge as usize].store(hwnd.0 as isize, Ordering::SeqCst);
        GATES.with(|g| {
            g.borrow_mut()[edge as usize] = Some(Gate {
                hwnd,
                edge,
                screen: RECT::default(),
                mode: Mode::Hidden,
                phase: 0.0,
                opened: std::time::Instant::now(),
                previous: Mode::Hidden,
                changed: std::time::Instant::now(),
                width: 10,
                height: 10,
                scale: 1.0,
                on_drop: on_drop.clone(),
            })
        });
        let target: IDropTarget = DropTarget { edge }.into();
        RegisterDragDrop(hwnd, &target)?;
    }
    std::thread::Builder::new()
        .name("portal-gate-hook".into())
        .spawn(|| unsafe { hook_thread() })
        .map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;

    // Debug aid: PORTAL_GATE_PREVIEW=1 opens the gate under the pointer for a
    // few seconds at startup (no drag needed).
    if std::env::var_os("PORTAL_GATE_PREVIEW").is_some() {
        store_cursor();
        for edge in Edge::ALL.into_iter().filter(|e| edge_enabled(*e)) {
            with_gate(edge, |g| {
                place(g);
                set_mode(g, Mode::Open);
                let _ = SetTimer(Some(g.hwnd), TIMER_CLOSE, 6000, None);
            });
        }
    }

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Mouse hook: detect a drag gesture starting anywhere.
// ---------------------------------------------------------------------------

/// Owns the low-level mouse hook. It does nothing but compare coordinates
/// and post messages, so it always answers within the system's hook
/// timeout. Windows silently drops low-level hooks that answer late, so the
/// hook is also re-registered every 30 seconds.
unsafe fn hook_thread() {
    const TIMER_REHOOK: usize = 1;
    let mut hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0).ok();
    trace!("hook installed: {}", hook.is_some());
    let _ = SetTimer(None, TIMER_REHOOK, 30_000, None);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        if msg.message == WM_TIMER {
            if let Some(h) = hook.take() {
                let _ = UnhookWindowsHookEx(h);
            }
            hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0).ok();
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// Posts `message` to every edge's gate; each decides whether it applies.
fn post_to_gate(message: u32) {
    for slot in &GATE_HWNDS {
        let hwnd = slot.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), message, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe fn store_cursor() {
    let mut cursor = POINT::default();
    let _ = GetCursorPos(&mut cursor);
    CURSOR_X.store(cursor.x, Ordering::Relaxed);
    CURSOR_Y.store(cursor.y, Ordering::Relaxed);
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        match wparam.0 as u32 {
            WM_LBUTTONDOWN => {
                trace!("button down {},{}", info.pt.x, info.pt.y);
                DOWN_X.store(info.pt.x, Ordering::Relaxed);
                DOWN_Y.store(info.pt.y, Ordering::Relaxed);
                BUTTON_DOWN.store(true, Ordering::Relaxed);
                DRAGGING.store(false, Ordering::Relaxed);
            }
            WM_MOUSEMOVE => {
                if DRAGGING.load(Ordering::Relaxed) {
                    CURSOR_X.store(info.pt.x, Ordering::Relaxed);
                    CURSOR_Y.store(info.pt.y, Ordering::Relaxed);
                }
                if BUTTON_DOWN.load(Ordering::Relaxed) && !DRAGGING.load(Ordering::Relaxed) {
                    let dx = (info.pt.x - DOWN_X.load(Ordering::Relaxed)).abs();
                    let dy = (info.pt.y - DOWN_Y.load(Ordering::Relaxed)).abs();
                    if dx > GetSystemMetrics(SM_CXDRAG) * 2 || dy > GetSystemMetrics(SM_CYDRAG) * 2 {
                        DRAGGING.store(true, Ordering::Relaxed);
                        CURSOR_X.store(info.pt.x, Ordering::Relaxed);
                        CURSOR_Y.store(info.pt.y, Ordering::Relaxed);
                        trace!("drag gesture; window move: {}", moving_a_window());
                        if !moving_a_window() {
                            post_to_gate(WM_GATE_SHOW);
                        }
                    }
                }
            }
            WM_LBUTTONUP => {
                BUTTON_DOWN.store(false, Ordering::Relaxed);
                if DRAGGING.swap(false, Ordering::Relaxed) {
                    post_to_gate(WM_GATE_HIDE);
                }
            }
            _ => {}
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// True while the foreground thread is in a window move/resize loop.
unsafe fn moving_a_window() -> bool {
    let fg = GetForegroundWindow();
    let thread = GetWindowThreadProcessId(fg, None);
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    GetGUIThreadInfo(thread, &mut info).is_ok() && (info.flags & GUI_INMOVESIZE).0 != 0
}

// ---------------------------------------------------------------------------
// Window: placement, animation, painting.
// ---------------------------------------------------------------------------

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(edge) = edge_of(hwnd) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    match msg {
        WM_GATE_SHOW => {
            trace!("show {edge:?}");
            with_gate(edge, |g| {
                if g.mode == Mode::Hidden && edge_enabled(edge) {
                    place(g);
                    set_mode(g, Mode::Armed);
                }
            });
            LRESULT(0)
        }
        WM_GATE_HIDE => {
            // Give a drop that is landing right now time to arrive.
            let _ = SetTimer(Some(hwnd), TIMER_CLOSE, 350, None);
            LRESULT(0)
        }
        WM_GATE_PREVIEW => {
            with_gate(edge, |g| {
                if g.mode == Mode::Hidden && edge_enabled(edge) {
                    store_cursor();
                    place(g);
                    set_mode(g, Mode::Open);
                    let _ = SetTimer(Some(hwnd), TIMER_PREVIEW, 1600, None);
                }
            });
            LRESULT(0)
        }
        WM_GATE_OUTCOME => {
            let outcome = if wparam.0 == 1 { Mode::Sent } else { Mode::Failed };
            with_gate(edge, |g| set_mode(g, outcome));
            let _ = SetTimer(
                Some(hwnd),
                TIMER_CLOSE,
                if outcome == Mode::Sent { 900 } else { 1800 },
                None,
            );
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_ANIMATE => {
                    with_gate(edge, |g| {
                        if g.mode != Mode::Armed {
                            g.phase = (g.phase + PHASE_STEP) % 1.0;
                            paint(g);
                        }
                    });
                }
                TIMER_PREVIEW => {
                    let _ = KillTimer(Some(hwnd), TIMER_PREVIEW);
                    // A real drag that arrived meanwhile takes over.
                    let shown = with_gate(edge, |g| {
                        let idle = g.mode == Mode::Open && !DRAGGING.load(Ordering::Relaxed);
                        if idle {
                            set_mode(g, Mode::Sent);
                        }
                        idle
                    });
                    if shown == Some(true) {
                        let _ = SetTimer(Some(hwnd), TIMER_CLOSE, 1100, None);
                    }
                }
                TIMER_CLOSE => {
                    let _ = KillTimer(Some(hwnd), TIMER_CLOSE);
                    with_gate(edge, |g| {
                        // Stay open while the result is showing or a drag is
                        // still hovering the portal.
                        if !matches!(g.mode, Mode::Open) || !DRAGGING.load(Ordering::Relaxed) {
                            set_mode(g, Mode::Hidden)
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Spans the gate's edge of the monitor under the cursor (the real screen
/// edge, not the work area, so a docked taskbar does not hide it), sized for
/// its DPI.
unsafe fn place(g: &mut Gate) {
    let mut cursor = POINT::default();
    let _ = GetCursorPos(&mut cursor);
    let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(monitor, &mut info);
    let (mut dx, mut dy) = (96u32, 96u32);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    g.scale = dx as f32 / 96.0;
    let screen = info.rcMonitor;
    g.screen = screen;
    g.width = match g.edge {
        Edge::Top => screen.right - screen.left,
        Edge::Right => screen.bottom - screen.top,
    };
}

unsafe fn set_mode(g: &mut Gate, mode: Mode) {
    let was = g.mode;
    g.mode = mode;
    g.height = gate_height(mode == Mode::Armed, g.scale);
    if mode == Mode::Hidden {
        let _ = KillTimer(Some(g.hwnd), TIMER_ANIMATE);
        let _ = ShowWindow(g.hwnd, SW_HIDE);
        return;
    }
    if mode == Mode::Open && was != Mode::Open {
        g.opened = std::time::Instant::now();
    }
    if mode != was {
        g.previous = was;
        g.changed = std::time::Instant::now();
    }
    paint(g);
    if was == Mode::Hidden {
        let _ = ShowWindow(g.hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(Some(g.hwnd), TIMER_ANIMATE, FRAME_MS, None);
    }
}

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

fn hex(v: u32) -> Rgb {
    Rgb(
        ((v >> 16) & 0xFF) as f32 / 255.0,
        ((v >> 8) & 0xFF) as f32 / 255.0,
        (v & 0xFF) as f32 / 255.0,
    )
}

/// Animation frame interval and how far the phase moves per frame: one
/// full cycle of the drifting rim takes about 6 s.
const FRAME_MS: u32 = 16;
const PHASE_STEP: f32 = FRAME_MS as f32 / 6000.0;
/// How long the portal takes to ease open.
const OPEN_MS: f32 = 380.0;
/// How long the colours take to turn into the sent or failed look.
const TINT_MS: f32 = 260.0;

/// Size of the portal `ms` after it opened: a damped ease that overshoots
/// by under 2% and settles at 1.
pub fn open_spring(ms: f32) -> f32 {
    let t = (ms / OPEN_MS).clamp(0.0, 1.0);
    let u = t - 1.0;
    // Ease-out-back with a barely visible overshoot.
    1.0 + 1.7 * u * u * u + 0.7 * u * u
}

/// The colours of one portal state. `core` is the dark centre, `a` and `b`
/// flow around the rim, `light` tints the hairline; `size` scales the lens.
#[derive(Clone, Copy)]
struct Look {
    core: Rgb,
    a: Rgb,
    b: Rgb,
    light: Rgb,
    size: f32,
}

/// One colour theme: the open portal (centre, two rim colours, edge light)
/// and the rim colours for "sent" and "failed".
struct Palette {
    core: u32,
    a: u32,
    b: u32,
    light: u32,
    sent: (u32, u32),
    failed: (u32, u32),
}

/// In the order of [`THEMES`]; the main window's themes.css matches these.
const PALETTES: [Palette; 6] = [
    // Indigo dawn: indigo and sky, a warm edge.
    Palette { core: 0x07080D, a: 0x7B86F7, b: 0x8FC7F5, light: 0xFFF6EE, sent: (0x6DD3A6, 0x8FC7F5), failed: (0xEE7A8C, 0xF3C3A4) },
    // Aurora teal: "sent" is sky, so it does not blend into the teal rim.
    Palette { core: 0x060C0E, a: 0x4FD1C5, b: 0x7FB7FF, light: 0xE8FFF6, sent: (0x8FC7F5, 0xD4ECFF), failed: (0xEE7A8C, 0xF3C3A4) },
    // Ember: "failed" is a deeper red, so it stands apart from the orange.
    Palette { core: 0x0D0708, a: 0xFF9A6B, b: 0xFFC98A, light: 0xFFF1E0, sent: (0x6DD3A6, 0xB8E8A0), failed: (0xE5484D, 0xFF8A80) },
    // Orchid dusk.
    Palette { core: 0x0A0710, a: 0xB08CFF, b: 0xF2A6D8, light: 0xFFEFF8, sent: (0x6DD3A6, 0x8FC7F5), failed: (0xEE7A8C, 0xF3C3A4) },
    // Mono glass: nearly colourless, so only results carry colour.
    Palette { core: 0x08090C, a: 0xC9D1E6, b: 0x8E9AB8, light: 0xFFFFFF, sent: (0x6DD3A6, 0xA8EBCB), failed: (0xEE7A8C, 0xF3C3A4) },
    // Deep ocean.
    Palette { core: 0x050810, a: 0x3F8CFF, b: 0x56D8F5, light: 0xEAF6FF, sent: (0x6DD3A6, 0x56D8F5), failed: (0xEE7A8C, 0xF3C3A4) },
];

fn look(theme: u8, mode_index: u8) -> Look {
    let p = &PALETTES[(theme as usize).min(PALETTES.len() - 1)];
    let (core, (a, b), light, size) = match mode_index {
        2 => (0x07100D, p.sent, 0xF2FFF8, 1.05),
        3 => (0x120809, p.failed, 0xFFF1EA, 1.0),
        _ => (p.core, (p.a, p.b), p.light, 1.0),
    };
    Look { core: hex(core), a: hex(a), b: hex(b), light: hex(light), size }
}

fn blend(from: Look, to: Look, t: f32) -> Look {
    Look {
        core: lerp(from.core, to.core, t),
        a: lerp(from.a, to.a, t),
        b: lerp(from.b, to.b, t),
        light: lerp(from.light, to.light, t),
        size: from.size + (to.size - from.size) * t,
    }
}

/// Renders the fully open portal into premultiplied BGRA.
pub fn render(
    width: i32,
    height: i32,
    scale: f32,
    mode_index: u8,
    phase: f32,
    center_x: f32,
) -> Vec<u8> {
    render_frame(width, height, scale, mode_index, phase, center_x, 1.0)
}

/// Renders the portal into premultiplied BGRA. `grow` is its size relative
/// to fully open (see [`open_spring`]). Pure function, also used in tests.
pub fn render_frame(
    width: i32,
    height: i32,
    scale: f32,
    mode_index: u8,
    phase: f32,
    center_x: f32,
    grow: f32,
) -> Vec<u8> {
    render_blend(width, height, scale, mode_index, mode_index, 1.0, phase, center_x, grow)
}

/// Renders the default style part-way (`mix`, 0 to 1) between the looks of
/// two modes, so a result fades in instead of switching.
pub fn render_blend(
    width: i32,
    height: i32,
    scale: f32,
    from_index: u8,
    mode_index: u8,
    mix: f32,
    phase: f32,
    center_x: f32,
    grow: f32,
) -> Vec<u8> {
    render_styled(
        width,
        height,
        scale,
        Style::default(),
        from_index,
        mode_index,
        mix,
        phase,
        center_x,
        grow,
    )
}

/// Renders the gate in `style` into premultiplied BGRA.
///
/// The portal is a dark lens hanging from the top edge: a thin band of
/// colour drifts around the inside of its rim, a hairline of warm light
/// holds the edge, and a faint glow spills outside it. The horizon is the
/// same lens stretched into a half oval from one side of the screen to the
/// other; it opens by spreading down from a line along the top edge.
pub fn render_styled(
    width: i32,
    height: i32,
    scale: f32,
    style: Style,
    from_index: u8,
    mode_index: u8,
    mix: f32,
    phase: f32,
    center_x: f32,
    grow: f32,
) -> Vec<u8> {
    use std::f32::consts::TAU;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for px in out.chunks_exact_mut(4) {
        px[3] = BAND_ALPHA;
    }
    if mode_index == 0 || grow <= 0.02 {
        // Armed (or not open yet): invisible band only.
        return out;
    }
    let mix = mix.clamp(0.0, 1.0);
    let Look { core, a, b, light, size } = if from_index == 0 || from_index == mode_index {
        look(style.theme, mode_index)
    } else {
        // Smoothstep, so the change has no hard start or stop.
        blend(
            look(style.theme, from_index),
            look(style.theme, mode_index),
            mix * mix * (3.0 - 2.0 * mix),
        )
    };
    let pulse = (phase * TAU).sin() * 0.5 + 0.5;
    let glow = 30.0 * scale;
    let depth_px = PORTAL_RADIUS * scale * size * (1.0 + 0.01 * pulse);
    let horizon = style.shape == Shape::Horizon;
    // Semi-axes (across, down) of the shape as drawn now, and its centre.
    let (ra, rb, cx) = if horizon {
        let half = width as f32 / 2.0;
        (half * (0.85 + 0.15 * grow.min(1.0)), depth_px * grow, half)
    } else {
        // Keep the whole (fully open) portal on screen.
        let lo = depth_px + glow;
        let cx = center_x.clamp(lo, (width as f32 - lo).max(lo));
        (depth_px * grow, depth_px * grow, cx)
    };
    let opacity = grow.clamp(0.0, 1.0);
    let spin = phase * TAU;
    let (cs, ss) = (spin.cos(), spin.sin());
    let (c2s, s2s) = ((2.0 * spin).cos(), (2.0 * spin).sin());
    let x0 = ((cx - ra - glow - 1.0).floor() as i32).max(0);
    let x1 = ((cx + ra + glow + 1.0).ceil() as i32).min(width);
    let y1 = ((rb + glow + 1.0).ceil() as i32).min(height);
    let hairline = 1.25 * scale;

    for y in 0..y1 {
        for x in x0..x1 {
            let fx = x as f32 + 0.5 - cx;
            let fy = y as f32 + 0.5;
            // Normalised radius: 0 at the centre, 1 on the rim.
            let (u, v) = (fx / ra, fy / rb);
            let n2 = u * u + v * v;
            let n = n2.sqrt();
            // Distance to the rim in pixels, negative inside: exact for the
            // circle, first-order for the oval (accurate near the rim).
            let sd = if horizon {
                let (gx, gy) = (fx / (ra * ra), fy / (rb * rb));
                let g = 2.0 * (gx * gx + gy * gy).sqrt();
                if g > 1e-6 { (n2 - 1.0) / g } else { -rb }
            } else {
                (fx * fx + fy * fy).sqrt() - ra
            };
            if sd >= glow {
                continue;
            }
            // Twice the angle round the rim, as sine and cosine (no trig per
            // pixel: the horizon covers the whole width of the screen).
            let (c1, s1) = if n > 1e-6 { (u / n, v / n) } else { (1.0, 0.0) };
            let (s2a, c2a) = (2.0 * s1 * c1, c1 * c1 - s1 * s1);
            // The rim colour drifts between the two hues as it goes round.
            let flow = 0.5 + 0.5 * (s2a * cs - c2a * ss);
            let hue = lerp(a, b, flow);
            let mut color = hue;
            let mut alpha = 0.0f32;

            // Faint glow outside the rim, falling off quickly.
            if sd >= 0.0 {
                let t = 1.0 - sd / glow;
                alpha = t * t * t * t * (0.24 + 0.06 * pulse);
            }
            // Body with anti-aliased edge.
            let cover = (0.5 - sd).clamp(0.0, 1.0);
            if cover > 0.0 {
                let t = n.min(1.0);
                // Colour rests in a thin band inside the rim and thins out
                // in slow waves; most of the lens stays dark.
                let wave = 0.6 + 0.4 * (s2a * c2s + c2a * s2s);
                let t2 = t * t;
                let hug = t2 * t2 * t * (0.3 + 0.3 * wave);
                let mut body = lerp(core, hue, hug);
                // A barely-there inner ring gives the lens depth.
                let ring = (t - 0.62) / 0.07;
                if ring.abs() < 4.0 {
                    let turn = 0.5 + 0.5 * (c2a * cs - s2a * ss);
                    body = lerp(body, b, (-ring * ring).exp() * 0.06 * turn);
                }
                // Hairline of warm light on the edge.
                let edge = (1.0 - (sd + hairline * 0.6).abs() / hairline).clamp(0.0, 1.0);
                body = lerp(body, lerp(hue, light, 0.55), edge * 0.8);
                color = lerp(color, body, cover);
                alpha = alpha * (1.0 - cover) + cover;
            }

            let al = (alpha * opacity).clamp(0.0, 1.0);
            if al * 255.0 < BAND_ALPHA as f32 {
                continue;
            }
            let i = ((y * width + x) * 4) as usize;
            out[i] = (color.2 * al * 255.0) as u8;
            out[i + 1] = (color.1 * al * 255.0) as u8;
            out[i + 2] = (color.0 * al * 255.0) as u8;
            out[i + 3] = (al * 255.0) as u8;
        }
    }
    out
}

unsafe fn paint(g: &mut Gate) {
    if g.mode == Mode::Hidden {
        return;
    }
    let index = |mode: Mode| match mode {
        Mode::Hidden | Mode::Armed => 0,
        Mode::Open => 1,
        Mode::Sent => 2,
        Mode::Failed => 3,
    };
    let mode_index = index(g.mode);
    let mix = g.changed.elapsed().as_secs_f32() * 1000.0 / TINT_MS;
    // The pointer's position along this gate's edge.
    let (pointer, start) = match g.edge {
        Edge::Top => (CURSOR_X.load(Ordering::Relaxed), g.screen.left),
        Edge::Right => (CURSOR_Y.load(Ordering::Relaxed), g.screen.top),
    };
    let center = if pointer == i32::MIN {
        g.width as f32 / 2.0
    } else {
        (pointer - start) as f32
    };
    let style = current_style();
    let r = PORTAL_RADIUS * g.scale;
    // The horizon always spans the screen; the portal follows the pointer.
    let center = if style.shape == Shape::Horizon {
        g.width as f32 / 2.0
    } else {
        center.clamp(r, (g.width as f32 - r).max(r))
    };
    let grow = if g.mode == Mode::Open {
        open_spring(g.opened.elapsed().as_secs_f32() * 1000.0)
    } else {
        1.0
    };
    let pixels = render_styled(
        g.width,
        g.height,
        g.scale,
        style,
        index(g.previous),
        mode_index,
        mix,
        g.phase,
        center,
        grow,
    );

    let screen = GetDC(None);
    let mem = CreateCompatibleDC(Some(screen));
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: g.width,
            biHeight: -g.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let Ok(mut bitmap) = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        return;
    };
    let old = SelectObject(mem, HGDIOBJ(bitmap.0));
    let len = pixels.len();
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, len);

    // Label inside the portal mouth. GDI clears alpha where it draws, so mark
    // those pixels opaque afterwards (the mouth behind them is opaque anyway).
    let label = match g.mode {
        Mode::Sent => "Sent through the portal".to_string(),
        Mode::Failed => "Could not send".to_string(),
        // The label waits until the mouth is wide enough to hold it.
        Mode::Open if grow > 0.92 => LABEL.lock().map(|l| l.clone()).unwrap_or_default(),
        _ => String::new(),
    };
    if !label.is_empty() {
        let font = CreateFontW(
            (17.0 * g.scale) as i32,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(mem, HGDIOBJ(font.0));
        SetBkMode(mem, TRANSPARENT);
        // Soft white (BGR), a little under full brightness.
        SetTextColor(mem, COLORREF(0x00F2EBE9));
        let mut text: Vec<u16> = label.encode_utf16().collect();
        let band = (60.0 * g.scale) as i32;
        let half = 105.0 * g.scale;
        let mut rect = RECT {
            left: (center - half) as i32,
            top: (34.0 * g.scale) as i32,
            right: (center + half) as i32,
            bottom: (34.0 * g.scale) as i32 + band / 2,
        };
        DrawTextW(
            mem,
            &mut text,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(mem, old_font);
        let _ = DeleteObject(HGDIOBJ(font.0));
        let view = std::slice::from_raw_parts_mut(bits as *mut u8, len);
        for (px, original) in view.chunks_exact_mut(4).zip(pixels.chunks_exact(4)) {
            if px[3] == 0 && original[3] > BAND_ALPHA {
                px[3] = 255;
            }
        }
    }

    // The right-edge gate: turn the finished picture (label included) so it
    // bulges in from the right, and draw that instead.
    let (dst, size) = match g.edge {
        Edge::Top => (
            POINT { x: g.screen.left, y: g.screen.top },
            SIZE { cx: g.width, cy: g.height },
        ),
        Edge::Right => {
            let drawn = std::slice::from_raw_parts(bits as *const u8, len);
            let turned = turn_to_right(drawn, g.width, g.height);
            let mut info = info;
            info.bmiHeader.biWidth = g.height;
            info.bmiHeader.biHeight = -g.width;
            let mut turned_bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(turned_bitmap) =
                CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut turned_bits, None, 0)
            else {
                SelectObject(mem, old);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                return;
            };
            std::ptr::copy_nonoverlapping(turned.as_ptr(), turned_bits as *mut u8, turned.len());
            // The upright bitmap is no longer needed; draw the turned one.
            SelectObject(mem, HGDIOBJ(turned_bitmap.0));
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            bitmap = turned_bitmap;
            (
                POINT { x: g.screen.right - g.height, y: g.screen.top },
                SIZE { cx: g.height, cy: g.width },
            )
        }
    };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let _ = UpdateLayeredWindow(
        g.hwnd,
        Some(screen),
        Some(&dst),
        Some(&size),
        Some(mem),
        Some(&src),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
    SelectObject(mem, old);
    let _ = DeleteObject(HGDIOBJ(bitmap.0));
    let _ = DeleteDC(mem);
    ReleaseDC(None, screen);
}

// ---------------------------------------------------------------------------
// OLE drop target.
// ---------------------------------------------------------------------------

#[implement(IDropTarget)]
struct DropTarget {
    edge: Edge,
}

unsafe fn global_bytes(data: &IDataObject, format: u16) -> Option<Vec<u8>> {
    let request = FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let mut medium = data.GetData(&request).ok()?;
    let handle = medium.u.hGlobal;
    let ptr = GlobalLock(handle) as *const u8;
    let bytes = if ptr.is_null() {
        None
    } else {
        let len = GlobalSize(handle).min(1024 * 1024);
        let v = std::slice::from_raw_parts(ptr, len).to_vec();
        let _ = GlobalUnlock(handle);
        Some(v)
    };
    ReleaseStgMedium(&mut medium);
    bytes
}

pub fn utf16_string(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

unsafe fn files(data: &IDataObject) -> Vec<PathBuf> {
    let request = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Ok(mut medium) = data.GetData(&request) else {
        return Vec::new();
    };
    let drop = HDROP(medium.u.hGlobal.0);
    let count = DragQueryFileW(drop, u32::MAX, None);
    let mut out = Vec::new();
    for i in 0..count.min(1000) {
        let len = DragQueryFileW(drop, i, None) as usize;
        let mut buf = vec![0u16; len + 1];
        let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
        out.push(PathBuf::from(String::from_utf16_lossy(&buf[..got])));
    }
    ReleaseStgMedium(&mut medium);
    out
}

/// Files first, then a browser link, then plain text.
unsafe fn extract(data: &IDataObject) -> Option<Dropped> {
    let paths = files(data);
    if !paths.is_empty() {
        return Some(Dropped::Files(paths));
    }
    let url_format = RegisterClipboardFormatW(w!("UniformResourceLocatorW")) as u16;
    for format in [url_format, CF_UNICODETEXT.0] {
        if let Some(bytes) = global_bytes(data, format) {
            let text = utf16_string(&bytes);
            if !text.trim().is_empty() {
                return Some(Dropped::Text(text));
            }
        }
    }
    None
}

unsafe fn offers_something(data: &IDataObject) -> bool {
    let url_format = RegisterClipboardFormatW(w!("UniformResourceLocatorW")) as u16;
    [CF_HDROP.0, url_format, CF_UNICODETEXT.0].iter().any(|&f| {
        let probe = FORMATETC {
            cfFormat: f,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        data.QueryGetData(&probe).is_ok()
    })
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // The window is only a thin strip along its edge while armed, so any
        // enter here means the drag hit that edge of the screen.
        CURSOR_X.store(pt.x, Ordering::Relaxed);
        CURSOR_Y.store(pt.y, Ordering::Relaxed);
        let ok = data.as_ref().is_some_and(|d| unsafe { offers_something(d) });
        trace!("drag enter {:?} at {},{} offers {ok}", self.edge, pt.x, pt.y);
        unsafe {
            *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            if ok {
                DRAGGING.store(true, Ordering::Relaxed);
                ACTIVE_EDGE.store(self.edge as u8, Ordering::SeqCst);
                with_gate(self.edge, |g| set_mode(g, Mode::Open));
            }
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        CURSOR_X.store(pt.x, Ordering::Relaxed);
        CURSOR_Y.store(pt.y, Ordering::Relaxed);
        // Past the portal: close back to the edge strip (the drag then goes
        // to whatever is under the pointer).
        let open = with_gate(self.edge, |g| {
            let depth = depth_from_edge(g.edge, g.screen, pt.x, pt.y);
            if g.mode == Mode::Open && !keeps_open(depth, g.scale) {
                unsafe { set_mode(g, Mode::Armed) };
            }
            g.mode == Mode::Open
        })
        .unwrap_or(false);
        unsafe {
            *effect = if open { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        // Back to the edge strip: the drag must hit the edge again.
        unsafe {
            with_gate(self.edge, |g| {
                if g.mode == Mode::Open {
                    set_mode(g, Mode::Armed)
                }
            });
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let dropped = data.as_ref().and_then(|d| unsafe { extract(d) });
        trace!("drop {:?}", dropped);
        unsafe {
            *effect = if dropped.is_some() { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
        match dropped {
            Some(item) => {
                DRAGGING.store(false, Ordering::Relaxed);
                ACTIVE_EDGE.store(self.edge as u8, Ordering::SeqCst);
                let callback = with_gate(self.edge, |g| g.on_drop.clone());
                if let Some(cb) = callback {
                    cb(item);
                }
            }
            None => report(Outcome::Failed),
        }
        Ok(())
    }
}
