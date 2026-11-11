uniffi::setup_scaffolding!();

pub mod device;
pub mod node;

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPairingResult {
    pub ok: bool,
    pub sas: String,
    pub handshake_hash_hex: String,
    pub both_finished: bool,
    pub messages: u32,
    pub elapsed_micros: u64,
    pub error: String,
}

fn run_spike() -> FfiPairingResult {
    match portal_core::spike::run_pairing_spike() {
        Ok(result) => FfiPairingResult {
            ok: true,
            sas: result.sas,
            handshake_hash_hex: result.handshake_hash_hex,
            both_finished: result.both_finished,
            messages: result.messages,
            elapsed_micros: result.elapsed_micros as u64,
            error: String::new(),
        },
        Err(error) => FfiPairingResult {
            ok: false,
            sas: String::new(),
            handshake_hash_hex: String::new(),
            both_finished: false,
            messages: 0,
            elapsed_micros: 0,
            error: error.to_string(),
        },
    }
}

#[uniffi::export]
pub fn core_version() -> String {
    portal_core::version().to_string()
}

#[uniffi::export]
pub fn pairing_spike() -> FfiPairingResult {
    let handle = std::thread::spawn(run_spike);
    handle.join().unwrap_or_else(|_| FfiPairingResult {
        ok: false,
        sas: String::new(),
        handshake_hash_hex: String::new(),
        both_finished: false,
        messages: 0,
        elapsed_micros: 0,
        error: "spike thread panicked".into(),
    })
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn pairing_spike_async() -> FfiPairingResult {
    match tokio::task::spawn_blocking(run_spike).await {
        Ok(result) => result,
        Err(error) => FfiPairingResult {
            ok: false,
            sas: String::new(),
            handshake_hash_hex: String::new(),
            both_finished: false,
            messages: 0,
            elapsed_micros: 0,
            error: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_exported() {
        assert_eq!(core_version(), portal_core::version());
    }

    #[test]
    fn sync_pairing_spike_completes() {
        let result = pairing_spike();
        assert!(result.ok, "{}", result.error);
        assert_eq!(result.messages, 3);
        assert_eq!(result.sas.len(), 6);
    }

    #[tokio::test]
    async fn async_pairing_spike_completes() {
        let result = pairing_spike_async().await;
        assert!(result.ok, "{}", result.error);
        assert!(result.both_finished);
    }
}
