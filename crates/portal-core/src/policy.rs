use crate::handlers::{auto_open_allowed, is_risky_name, ItemKind};
use crate::transport::PathKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerPolicy {
    pub auto_accept_in: bool,
    pub auto_accept_out: bool,
    pub auto_open_safe: bool,
    pub confirm_risky: bool,
    pub max_metered_bytes: u64,
    pub quiet_mode: bool,
    pub scope_clipboard: bool,
    pub scope_notifications: bool,
    pub scope_remote_input: bool,
    pub scope_photo_backup: bool,
    pub allowed_paths: String,
}

impl Default for PeerPolicy {
    fn default() -> Self {
        Self {
            auto_accept_in: true,
            auto_accept_out: true,
            auto_open_safe: true,
            confirm_risky: true,
            max_metered_bytes: 20 * 1024 * 1024,
            quiet_mode: false,
            scope_clipboard: false,
            scope_notifications: false,
            scope_remote_input: false,
            scope_photo_backup: false,
            allowed_paths: "lan,hotspot,wfd,webrtc,relay,ble".into(),
        }
    }
}

impl PeerPolicy {
    pub fn path_allowed(&self, path: PathKind) -> bool {
        self.allowed_paths
            .split(',')
            .map(str::trim)
            .any(|value| value == path.as_str())
    }

    pub fn clipboard_allowed(&self) -> bool {
        self.scope_clipboard
    }

    pub fn notifications_allowed(&self) -> bool {
        self.scope_notifications
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDecision {
    Allow,
    Confirm(String),
    Block(String),
}

pub fn evaluate_incoming(
    policy: &PeerPolicy,
    path: PathKind,
    size: u64,
    metered: bool,
    name: &str,
    kind: ItemKind,
) -> PolicyDecision {
    if !policy.path_allowed(path) {
        return PolicyDecision::Block(format!("path {} is disabled", path.as_str()));
    }
    if metered && size > policy.max_metered_bytes {
        return PolicyDecision::Confirm("metered data limit exceeded".into());
    }
    if kind == ItemKind::File && is_risky_name(name) && policy.confirm_risky {
        return PolicyDecision::Confirm("risky file type".into());
    }
    if !policy.auto_accept_in {
        return PolicyDecision::Confirm("incoming transfers require approval".into());
    }
    PolicyDecision::Allow
}

pub fn should_auto_open(policy: &PeerPolicy, name: &str, kind: ItemKind) -> bool {
    policy.auto_open_safe && auto_open_allowed(name, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_sensitive_scopes_off() {
        let policy = PeerPolicy::default();
        assert!(!policy.clipboard_allowed());
        assert!(!policy.notifications_allowed());
        assert!(policy.confirm_risky);
    }

    #[test]
    fn disabled_path_is_blocked() {
        let policy = PeerPolicy {
            allowed_paths: "lan".into(),
            ..PeerPolicy::default()
        };
        assert_eq!(
            evaluate_incoming(&policy, PathKind::Relay, 10, false, "a.txt", ItemKind::File),
            PolicyDecision::Block("path relay is disabled".into())
        );
    }

    #[test]
    fn metered_large_transfer_requires_confirmation() {
        let policy = PeerPolicy::default();
        assert!(matches!(
            evaluate_incoming(
                &policy,
                PathKind::WebRtc,
                policy.max_metered_bytes + 1,
                true,
                "video.mp4",
                ItemKind::File
            ),
            PolicyDecision::Confirm(_)
        ));
    }

    #[test]
    fn risky_files_require_confirmation_but_never_auto_open() {
        let policy = PeerPolicy::default();
        assert!(matches!(
            evaluate_incoming(
                &policy,
                PathKind::Lan,
                10,
                false,
                "setup.exe",
                ItemKind::File
            ),
            PolicyDecision::Confirm(_)
        ));
        assert!(!should_auto_open(&policy, "setup.exe", ItemKind::File));
        assert!(should_auto_open(&policy, "notes.txt", ItemKind::File));
    }
}
