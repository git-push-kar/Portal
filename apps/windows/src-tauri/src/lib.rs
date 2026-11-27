//! Portal for Windows: a Tauri shell around the shared Rust node.
//!
//! - Identity and peers are wrapped with DPAPI under %LOCALAPPDATA%\Portal.
//! - Received files go to %USERPROFILE%\Downloads\Portal and are never opened
//!   automatically; the UI can only reveal them in Explorer on a user click.
//! - Files dropped on the window arrive through Tauri's native OLE drop target
//!   (WindowEvent::DragDrop) and are sent to the chosen paired device.

#[doc(hidden)]
pub mod gate;
mod toast;
#[doc(hidden)]
pub mod tray;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use portal_core::keystore::DpapiProtector;
use portal_core::node::{
    pairing_link, Decision, Node, NodeConfig, NodeEvent, NodeEvents, PeerInfo,
};
use serde_json::{json, Value};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WindowEvent};

struct Portal {
    node: Arc<Node>,
    downloads: PathBuf,
    /// %LOCALAPPDATA%\Portal: identity, peers, and appearance.json.
    data: PathBuf,
    /// Device the drag gate sends to (the one selected in the main window).
    target: Arc<std::sync::Mutex<Option<String>>>,
}

/// The gate's target: the selected device if it is still paired, else the
/// first paired device.
fn gate_target(node: &Node, chosen: &std::sync::Mutex<Option<String>>) -> Option<PeerInfo> {
    let peers = node.peers();
    let wanted = chosen.lock().ok().and_then(|c| c.clone());
    peers
        .iter()
        .find(|p| Some(&p.dev_id_hex) == wanted.as_ref())
        .or(peers.first())
        .cloned()
}

/// The chosen colour theme, drag gate shape, and the screen edges the gate
/// waits on, kept in appearance.json.
/// Missing or unknown values fall back to the first of each list.
fn load_appearance(data: &Path) -> Value {
    let saved: Value = std::fs::read_to_string(data.join("appearance.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    let pick = |key: &str, names: &[&str]| {
        let name = saved.get(key).and_then(Value::as_str).filter(|n| names.contains(n));
        name.unwrap_or(names[0]).to_string()
    };
    json!({
        "theme": pick("theme", &gate::THEMES),
        "gate": pick("gate", &gate::SHAPES),
        "edge": pick("edge", &gate::EDGES),
    })
}

fn apply_appearance(value: &Value) {
    let name = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    gate::set_style(gate::Style::named(&name("theme"), &name("gate")));
    gate::set_edges(&gate::edges_named(&name("edge")));
}

#[tauri::command]
fn get_appearance(portal: State<'_, Portal>) -> Value {
    load_appearance(&portal.data)
}

/// Saves the appearance, applies it to the drag gate, and tells every
/// window (the pop-ups follow the theme too).
#[tauri::command]
fn set_appearance(
    app: AppHandle,
    portal: State<'_, Portal>,
    theme: String,
    gate: String,
    edge: String,
) -> Result<Value, String> {
    if !gate::THEMES.contains(&theme.as_str())
        || !gate::SHAPES.contains(&gate.as_str())
        || !gate::EDGES.contains(&edge.as_str())
    {
        return Err(format!("Unknown appearance: {theme}, {gate}, {edge}"));
    }
    let value = json!({ "theme": theme, "gate": gate, "edge": edge });
    std::fs::write(portal.data.join("appearance.json"), value.to_string()).map_err(|e| e.to_string())?;
    apply_appearance(&value);
    let _ = app.emit("appearance", &value);
    Ok(value)
}

/// Opens the drag gate briefly so the chosen look can be seen.
#[tauri::command]
fn preview_gate() {
    gate::preview();
}

fn refresh_gate_label(node: &Node, chosen: &std::sync::Mutex<Option<String>>) {
    match gate_target(node, chosen) {
        Some(peer) => gate::set_label(&format!("Drop to send to {}", peer.name)),
        None => gate::set_label("Pair a phone to send"),
    }
}

/// Sends whatever was dropped into the gate. Runs on its own thread.
fn send_dropped(app: AppHandle, node: Arc<Node>, chosen: Arc<std::sync::Mutex<Option<String>>>, item: gate::Dropped) {
    std::thread::spawn(move || {
        let Some(peer) = gate_target(&node, &chosen) else {
            gate::report(gate::Outcome::Failed);
            return;
        };
        let result = match item {
            gate::Dropped::Text(text) => node.send_text(&peer.dev_id_hex, &text).map(|_| ()),
            gate::Dropped::Files(paths) => node.send_paths(&peer.dev_id_hex, paths).map(|_| ()),
        };
        match result {
            Ok(()) => gate::report(gate::Outcome::Sent),
            Err(e) => {
                gate::report(gate::Outcome::Failed);
                toast::notify(&app, json!({ "type": "error", "title": "Could not send", "text": e.to_string() }));
            }
        }
    });
}

fn peer_json(p: &PeerInfo) -> Value {
    json!({
        "id": p.dev_id_hex,
        "name": p.name,
        "fingerprint": p.fingerprint,
        "autoAccept": p.auto_accept
    })
}

/// The UI only ever sees plain JSON; no secrets (QR PSKs excepted, which are
/// shown on purpose) cross this boundary.
fn event_json(event: &NodeEvent) -> Value {
    match event {
        NodeEvent::PairingCode { pairing_id, sas } => {
            json!({ "type": "pairingCode", "pairingId": pairing_id, "sas": sas })
        }
        NodeEvent::Paired { pairing_id, peer } => {
            json!({ "type": "paired", "pairingId": pairing_id, "peer": peer_json(peer) })
        }
        NodeEvent::PairingFailed { pairing_id, reason } => {
            json!({ "type": "pairingFailed", "pairingId": pairing_id, "reason": reason })
        }
        NodeEvent::TextReceived { peer, text } => {
            json!({ "type": "text", "peer": peer_json(peer), "text": text })
        }
        NodeEvent::UrlReceived { peer, url } => {
            json!({ "type": "url", "peer": peer_json(peer), "url": url })
        }
        NodeEvent::TransferRequest {
            transfer_id,
            peer,
            items,
            total_bytes,
        } => json!({
            "type": "transferRequest", "transferId": transfer_id, "peer": peer_json(peer),
            "total": total_bytes,
            "items": items.iter().map(|i| json!({
                "name": i.name, "size": i.size, "risky": i.risky
            })).collect::<Vec<_>>()
        }),
        NodeEvent::TransferStarted {
            transfer_id,
            peer,
            incoming,
            items,
            total_bytes,
        } => json!({
            "type": "transferStarted", "transferId": transfer_id, "peer": peer_json(peer),
            "incoming": incoming, "items": items, "total": total_bytes
        }),
        NodeEvent::TransferProgress {
            transfer_id,
            done,
            total,
        } => json!({ "type": "progress", "transferId": transfer_id, "done": done, "total": total }),
        NodeEvent::TransferCompleted {
            transfer_id,
            peer,
            incoming,
            items,
        } => json!({
            "type": "transferCompleted", "transferId": transfer_id, "peer": peer_json(peer),
            "incoming": incoming,
            "items": items.iter().map(|i| json!({
                "name": i.name, "path": i.path.to_string_lossy(), "size": i.size, "risky": i.risky
            })).collect::<Vec<_>>()
        }),
        NodeEvent::TransferFailed {
            transfer_id,
            reason,
        } => json!({ "type": "transferFailed", "transferId": transfer_id, "reason": reason }),
    }
}

struct Emit(AppHandle);

impl NodeEvents for Emit {
    fn on_event(&self, event: NodeEvent) {
        let payload = event_json(&event);
        if matches!(event, NodeEvent::Paired { .. }) {
            if let Some(portal) = self.0.try_state::<Portal>() {
                refresh_gate_label(&portal.node, &portal.target);
            }
        }
        // Text, links, file requests, and transfer progress pop out of the
        // portal as notifications.
        if matches!(
            event,
            NodeEvent::TextReceived { .. }
                | NodeEvent::UrlReceived { .. }
                | NodeEvent::TransferRequest { .. }
                | NodeEvent::TransferStarted { .. }
                | NodeEvent::TransferProgress { .. }
                | NodeEvent::TransferCompleted { .. }
                | NodeEvent::TransferFailed { .. }
        ) {
            toast::notify(&self.0, payload.clone());
        }
        let _ = self.0.emit("portal", payload);
    }
}

/// The user's Downloads folder as Windows knows it, which follows the folder
/// if it was moved (another drive, OneDrive). Falls back to
/// %USERPROFILE%\Downloads.
fn downloads_dir() -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    // SAFETY: the returned buffer is owned by us and freed exactly once.
    unsafe {
        if let Ok(raw) = SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None) {
            let path = raw.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(raw.0 as *const _));
            if let Some(path) = path.filter(|p| p.is_absolute()) {
                return path;
            }
        }
    }
    env_dir("USERPROFILE", ".").join("Downloads")
}

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(fallback))
}

fn qr_svg(text: &str) -> Result<String, String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M)
        .map_err(|e| e.to_string())?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(260, 260)
        .quiet_zone(true)
        .build())
}

/// Whether the main window is on screen; the page pauses its animations
/// while it is not.
#[tauri::command]
fn main_visible(window: tauri::Window) -> bool {
    window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false)
}

#[tauri::command]
fn set_target(portal: State<'_, Portal>, peer: Option<String>) {
    if let Ok(mut t) = portal.target.lock() {
        *t = peer;
    }
    refresh_gate_label(&portal.node, &portal.target);
}

#[tauri::command]
fn status(portal: State<'_, Portal>) -> Value {
    let node = &portal.node;
    json!({
        "name": node.device_name(),
        "fingerprint": node.fingerprint(),
        "port": node.port(),
        "downloads": portal.downloads.to_string_lossy(),
        "peers": node.peers().iter().map(peer_json).collect::<Vec<_>>(),
    })
}

#[tauri::command]
fn create_offer(portal: State<'_, Portal>) -> Result<Value, String> {
    let (text, expires) = portal
        .node
        .create_pairing_offer()
        .map_err(|e| e.to_string())?;
    let link = pairing_link(&text);
    Ok(json!({ "svg": qr_svg(&link)?, "text": link, "expires": expires }))
}

#[tauri::command]
fn cancel_offer(portal: State<'_, Portal>) {
    portal.node.cancel_pairing_offer();
}

#[tauri::command]
fn pair_with_code(portal: State<'_, Portal>, code: String) -> Result<u64, String> {
    portal.node.pair_with_qr(&code).map_err(|e| e.to_string())
}

#[tauri::command]
fn confirm_pairing(portal: State<'_, Portal>, pairing_id: u64, accept: bool) -> bool {
    portal.node.confirm_pairing(pairing_id, accept)
}

#[tauri::command]
fn respond_transfer(portal: State<'_, Portal>, transfer_id: u64, accept: bool, always: bool) -> bool {
    portal
        .node
        .respond_transfer(transfer_id, Decision { accept, always })
}

#[tauri::command]
fn set_auto_accept(portal: State<'_, Portal>, peer: String, value: bool) -> Result<bool, String> {
    portal
        .node
        .set_auto_accept(&peer, value)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn forget_peer(portal: State<'_, Portal>, peer: String) -> Result<bool, String> {
    portal.node.forget_peer(&peer).map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_text(portal: State<'_, Portal>, peer: String, text: String) -> Result<(), String> {
    let node = portal.node.clone();
    tauri::async_runtime::spawn_blocking(move || node.send_text(&peer, &text))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn send_paths(portal: State<'_, Portal>, peer: String, paths: Vec<String>) -> Result<u64, String> {
    portal
        .node
        .send_paths(&peer, paths.into_iter().map(PathBuf::from).collect())
        .map_err(|e| e.to_string())
}

/// What `send_clipboard` found and sent, for the UI.
fn clipboard_payload() -> Result<Clip, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    // Files copied in Explorer come first: they are what the user means.
    if let Ok(files) = clipboard.get().file_list() {
        if !files.is_empty() {
            return Ok(Clip::Files(files));
        }
    }
    if let Ok(image) = clipboard.get_image() {
        return Ok(Clip::Image(image_to_png(&image)?));
    }
    match clipboard.get_text() {
        Ok(text) if !text.trim().is_empty() => Ok(Clip::Text(text)),
        _ => Err("The clipboard is empty or holds something Portal cannot send".into()),
    }
}

enum Clip {
    Files(Vec<PathBuf>),
    Image(PathBuf),
    Text(String),
}

/// Saves a clipboard image as a PNG in %TEMP%\Portal so it can be sent as a file.
fn image_to_png(image: &arboard::ImageData) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("Portal");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("Clipboard image {stamp}.png"));
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        image.width as u32,
        image.height as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&image.bytes))
        .map_err(|e| e.to_string())?;
    Ok(path)
}

/// Sends whatever is on the clipboard: copied files, an image (as PNG), or
/// text/links. Returns a short description for the UI.
#[tauri::command]
async fn send_clipboard(portal: State<'_, Portal>, peer: String) -> Result<Value, String> {
    let node = portal.node.clone();
    tauri::async_runtime::spawn_blocking(move || {
        match clipboard_payload()? {
            Clip::Files(files) => {
                let names: Vec<String> = files
                    .iter()
                    .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect();
                node.send_paths(&peer, files).map_err(|e| e.to_string())?;
                Ok(json!({ "kind": "files", "names": names }))
            }
            Clip::Image(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                node.send_paths(&peer, vec![path]).map_err(|e| e.to_string())?;
                Ok(json!({ "kind": "image", "names": [name] }))
            }
            Clip::Text(text) => {
                node.send_text(&peer, &text).map_err(|e| e.to_string())?;
                Ok(json!({ "kind": "text", "names": [text.chars().take(40).collect::<String>()] }))
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Shows a received file in Explorer. Never executes or opens the file.
#[tauri::command]
fn reveal(portal: State<'_, Portal>, path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    let canonical = path.canonicalize().map_err(|e| e.to_string())?;
    let root = portal
        .downloads
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !canonical.starts_with(&root) {
        return Err("only received files can be revealed".into());
    }
    // Explorer parses its own command line: a quoted "/select,C: b.pdf"
    // (what .arg() produces for a path with spaces) makes it ignore the path
    // and open Documents. Only the path itself may be quoted.
    use std::os::windows::process::CommandExt;
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_downloads(portal: State<'_, Portal>) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(&portal.downloads)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Opens a received http(s) link in the default browser after a user click.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let ok = (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(|c| c.is_whitespace() || c == '"' || c.is_control());
    if !ok {
        return Err("not a web link".into());
    }
    // rundll32 hands the URL to the registered protocol handler without a
    // shell, so it cannot be interpreted as a command line.
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if !tray::should_start(&args) {
        return;
    }
    let background = tray::background_launch(&args);
    tauri::Builder::default()
        // One Portal per user: launching it again (Start menu, or the exe)
        // just brings the running one to the front.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !tray::background_launch(&args) {
                tray::show_main(app);
            }
        }))
        .manage(toast::ToastState::default())
        .setup(move |app| {
            let data = env_dir("LOCALAPPDATA", ".").join("Portal");
            let downloads = downloads_dir().join("Portal");
            let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into());
            // Portal should keep working without being opened: the first run
            // turns on Start with Windows (hidden, in the tray). If the user
            // turns it off later, it stays off.
            let first_run_marker = data.join("autostart-initialized");
            if !first_run_marker.exists() {
                let _ = std::fs::create_dir_all(&data);
                tray::set_autostart(true);
                let _ = std::fs::write(&first_run_marker, b"1");
            } else {
                std::thread::spawn(tray::sync_keepalive);
            }
            let mut config = NodeConfig::new(data.clone(), downloads.clone(), &name);
            // Optional relay for when LAN is unavailable: PORTAL_RELAY or a
            // one-line `relay.txt` (host:port) next to the identity.
            config.relay = std::env::var("PORTAL_RELAY")
                .ok()
                .or_else(|| std::fs::read_to_string(data.join("relay.txt")).ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let node = Node::start(
                config,
                Arc::new(DpapiProtector),
                Arc::new(Emit(app.handle().clone())),
            )
            .map_err(|e| format!("Portal could not start: {e}"))?;
            let node = Arc::new(node);
            let target = Arc::new(std::sync::Mutex::new(None));
            refresh_gate_label(&node, &target);
            apply_appearance(&load_appearance(&data));
            {
                let (app, node, target) = (app.handle().clone(), node.clone(), target.clone());
                gate::start(Arc::new(move |item| {
                    send_dropped(app.clone(), node.clone(), target.clone(), item)
                }));
            }
            app.manage(Portal {
                node,
                downloads,
                data,
                target,
            });
            // Load the pop-up window now, hidden, so it is listening before
            // the first text or file arrives.
            toast::preload(app.handle());
            tray::install(app.handle())?;
            if let Some(window) = app.get_webview_window("main") {
                tray::fit_to_screen(&window);
            }
            // Started at sign-in or by the keep-alive task: stay in the tray
            // until opened.
            if background {
                tray::hide_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window hides it to the tray; Portal keeps
            // receiving. Quit from the tray menu.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    tray::hide_main(window.app_handle());
                    return;
                }
            }
            if let WindowEvent::DragDrop(drop) = event {
                let payload = match drop {
                    DragDropEvent::Enter { .. } => json!({ "type": "enter" }),
                    DragDropEvent::Leave => json!({ "type": "leave" }),
                    DragDropEvent::Drop { paths, position } => {
                        // Logical pixels, so the UI can animate from the drop point.
                        let scale = window.scale_factor().unwrap_or(1.0);
                        json!({
                            "type": "drop",
                            "paths": paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(),
                            "position": { "x": position.x / scale, "y": position.y / scale }
                        })
                    }
                    _ => return,
                };
                let _ = window.emit("portal-drag", payload);
            }
        })
        .invoke_handler(tauri::generate_handler![
            status,
            create_offer,
            cancel_offer,
            pair_with_code,
            confirm_pairing,
            forget_peer,
            send_text,
            send_paths,
            reveal,
            open_downloads,
            open_url,
            set_target,
            send_clipboard,
            respond_transfer,
            set_auto_accept,
            toast::toast_ready,
            toast::toast_resize,
            toast::toast_hide,
            toast::copy_text,
            main_visible,
            get_appearance,
            set_appearance,
            preview_gate
        ])
        .run(tauri::generate_context!())
        .expect("error while running Portal");
}
