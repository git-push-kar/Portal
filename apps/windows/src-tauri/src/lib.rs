//! Portal for Windows: a Tauri shell around the shared Rust node.
//!
//! - Identity and peers are wrapped with DPAPI under %LOCALAPPDATA%\Portal.
//! - Received files go to %USERPROFILE%\Downloads\Portal and are never opened
//!   automatically; the UI can only reveal them in Explorer on a user click.
//! - Files dropped on the window arrive through Tauri's native OLE drop target
//!   (WindowEvent::DragDrop) and are sent to the chosen paired device.

mod toast;

use std::path::PathBuf;
use std::sync::Arc;

use portal_core::keystore::DpapiProtector;
use portal_core::node::{pairing_link, Node, NodeConfig, NodeEvent, NodeEvents, PeerInfo};
use serde_json::{json, Value};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WindowEvent};

struct Portal {
    node: Arc<Node>,
    downloads: PathBuf,
}

fn peer_json(p: &PeerInfo) -> Value {
    json!({ "id": p.dev_id_hex, "name": p.name, "fingerprint": p.fingerprint })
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
        // Text and links pop out of the portal as notifications with Copy.
        if matches!(event, NodeEvent::TextReceived { .. } | NodeEvent::UrlReceived { .. }) {
            toast::notify(&self.0, payload.clone());
        }
        let _ = self.0.emit("portal", payload);
    }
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
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", path.display()))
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
    tauri::Builder::default()
        .manage(toast::ToastState::default())
        .setup(|app| {
            let data = env_dir("LOCALAPPDATA", ".").join("Portal");
            let downloads = env_dir("USERPROFILE", ".").join("Downloads").join("Portal");
            let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into());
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
            app.manage(Portal {
                node: Arc::new(node),
                downloads,
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(drop) = event {
                let payload = match drop {
                    DragDropEvent::Enter { .. } => json!({ "type": "enter" }),
                    DragDropEvent::Leave => json!({ "type": "leave" }),
                    DragDropEvent::Drop { paths, .. } => json!({
                        "type": "drop",
                        "paths": paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()
                    }),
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
            toast::toast_ready,
            toast::toast_resize,
            toast::toast_hide,
            toast::copy_text
        ])
        .run(tauri::generate_context!())
        .expect("error while running Portal");
}
