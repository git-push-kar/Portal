pub const SCHEMA_VERSION: u32 = 1;
pub const SCHEMA_V1: &str = include_str!("../migrations/0001_init.sql");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_contains_required_tables() {
        for table in [
            "identity",
            "peer",
            "peer_policy",
            "transfer",
            "item",
            "chunk_state",
            "clip_history",
            "handler",
            "rule",
            "setting",
            "audit_log",
            "item_fts",
        ] {
            assert!(SCHEMA_V1.contains(table), "missing {table}");
        }
    }

    #[test]
    fn schema_never_contains_plaintext_private_key_column() {
        assert!(!SCHEMA_V1.contains("private_key"));
        assert!(!SCHEMA_V1.contains("psk"));
    }

    #[test]
    fn schema_version_is_positive() {
        assert_eq!(SCHEMA_VERSION, 1);
    }
}
