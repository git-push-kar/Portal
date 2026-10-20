pub mod events;
pub mod framing;
pub mod handlers;
pub mod identity;
pub mod pairing;
pub mod policy;
pub mod rules;
pub mod session;
pub mod spike;
pub mod store;
pub mod transfer;
pub mod transport;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn version() -> &'static str {
    VERSION
}
