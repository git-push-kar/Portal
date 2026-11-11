pub mod conn;
pub mod discovery;
pub mod engine;
pub mod envelope;
pub mod events;
pub mod framing;
pub mod handlers;
pub mod handshake;
pub mod identity;
pub mod keystore;
pub mod node;
pub mod pairing;
pub mod pairing_flow;
pub mod peers;
pub mod policy;
pub mod relay;
pub mod replay;
pub mod rules;
pub mod session;
pub mod spike;
pub mod store;
pub mod transfer;
pub mod transport;
pub mod wire;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn version() -> &'static str {
    VERSION
}
