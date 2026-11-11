use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use x25519_dalek::{PublicKey, StaticSecret};

pub const DEVICE_ID_LEN: usize = 16;
pub const STATIC_KEY_LEN: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("keystore failure: {0}")]
    KeyStore(String),
    #[error("invalid device id length")]
    InvalidDeviceId,
}

pub trait KeyStore {
    type Error: std::error::Error + Send + Sync + 'static;

    fn load_device_secret(
        &self,
        dev_id: &[u8; DEVICE_ID_LEN],
    ) -> Result<Option<[u8; STATIC_KEY_LEN]>, Self::Error>;

    fn store_device_secret(
        &self,
        dev_id: &[u8; DEVICE_ID_LEN],
        secret: &[u8; STATIC_KEY_LEN],
    ) -> Result<(), Self::Error>;

    fn delete_device_secret(&self, dev_id: &[u8; DEVICE_ID_LEN]) -> Result<(), Self::Error>;
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId(#[serde(with = "serde_bytes")] pub [u8; DEVICE_ID_LEN]);

impl std::fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeviceId({})", hex::encode(self.0))
    }
}

impl DeviceId {
    pub fn generate() -> Self {
        let mut bytes = [0u8; DEVICE_ID_LEN];
        rand_core::RngCore::fill_bytes(&mut OsRng, &mut bytes);
        Self(bytes)
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self, IdentityError> {
        let array: [u8; DEVICE_ID_LEN] = bytes
            .try_into()
            .map_err(|_| IdentityError::InvalidDeviceId)?;
        Ok(Self(array))
    }

    pub fn as_bytes(&self) -> &[u8; DEVICE_ID_LEN] {
        &self.0
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }
}

pub struct DeviceIdentity {
    dev_id: DeviceId,
    static_secret: StaticSecret,
    static_public: PublicKey,
}

impl DeviceIdentity {
    pub fn generate() -> Self {
        let static_secret = StaticSecret::random_from_rng(OsRng);
        let static_public = PublicKey::from(&static_secret);
        Self {
            dev_id: DeviceId::generate(),
            static_secret,
            static_public,
        }
    }

    pub fn from_secret(dev_id: DeviceId, secret: [u8; STATIC_KEY_LEN]) -> Self {
        let static_secret = StaticSecret::from(secret);
        let static_public = PublicKey::from(&static_secret);
        Self {
            dev_id,
            static_secret,
            static_public,
        }
    }

    pub fn load_or_create<K: KeyStore>(
        keystore: &K,
        dev_id: DeviceId,
    ) -> Result<Self, IdentityError>
    where
        K::Error: std::fmt::Display,
    {
        if let Some(secret) = keystore
            .load_device_secret(dev_id.as_bytes())
            .map_err(|e| IdentityError::KeyStore(e.to_string()))?
        {
            return Ok(Self::from_secret(dev_id, secret));
        }
        // The new identity must keep the caller's device ID; otherwise the
        // first run and every later load would disagree about who we are.
        let static_secret = StaticSecret::random_from_rng(OsRng);
        let identity = Self {
            dev_id,
            static_public: PublicKey::from(&static_secret),
            static_secret,
        };
        keystore
            .store_device_secret(dev_id.as_bytes(), &identity.static_secret.to_bytes())
            .map_err(|e| IdentityError::KeyStore(e.to_string()))?;
        Ok(identity)
    }

    pub fn dev_id(&self) -> DeviceId {
        self.dev_id
    }

    pub fn static_public(&self) -> &PublicKey {
        &self.static_public
    }

    pub fn static_public_bytes(&self) -> [u8; STATIC_KEY_LEN] {
        self.static_public.to_bytes()
    }

    pub fn fingerprint(&self) -> String {
        let hash = blake3::hash(&self.static_public.to_bytes());
        hash.to_hex().chars().take(16).collect()
    }

    pub fn secret_bytes(&self) -> [u8; STATIC_KEY_LEN] {
        self.static_secret.to_bytes()
    }

    /// X25519 between this device's static key and a peer's. Both sides of a
    /// pairing compute the same value; nobody else can.
    pub fn shared_secret(
        &self,
        peer_static: &[u8; STATIC_KEY_LEN],
    ) -> zeroize::Zeroizing<[u8; 32]> {
        let shared = self
            .static_secret
            .diffie_hellman(&PublicKey::from(*peer_static));
        zeroize::Zeroizing::new(shared.to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryStore {
        keys: Mutex<HashMap<[u8; DEVICE_ID_LEN], [u8; STATIC_KEY_LEN]>>,
    }

    impl KeyStore for MemoryStore {
        type Error = std::io::Error;

        fn load_device_secret(
            &self,
            dev_id: &[u8; DEVICE_ID_LEN],
        ) -> Result<Option<[u8; STATIC_KEY_LEN]>, Self::Error> {
            Ok(self.keys.lock().unwrap().get(dev_id).copied())
        }

        fn store_device_secret(
            &self,
            dev_id: &[u8; DEVICE_ID_LEN],
            secret: &[u8; STATIC_KEY_LEN],
        ) -> Result<(), Self::Error> {
            self.keys.lock().unwrap().insert(*dev_id, *secret);
            Ok(())
        }

        fn delete_device_secret(&self, dev_id: &[u8; DEVICE_ID_LEN]) -> Result<(), Self::Error> {
            self.keys.lock().unwrap().remove(dev_id);
            Ok(())
        }
    }

    #[test]
    fn generated_identity_has_expected_lengths() {
        let identity = DeviceIdentity::generate();
        assert_eq!(identity.dev_id().as_bytes().len(), 16);
        assert_eq!(identity.static_public_bytes().len(), 32);
        assert_eq!(identity.fingerprint().len(), 16);
    }

    #[test]
    fn identity_is_stable_when_loaded_from_keystore() {
        let store = MemoryStore::default();
        let dev_id = DeviceId::generate();
        let first = DeviceIdentity::load_or_create(&store, dev_id).unwrap();
        let second = DeviceIdentity::load_or_create(&store, dev_id).unwrap();
        assert_eq!(first.dev_id(), dev_id);
        assert_eq!(second.dev_id(), dev_id);
        assert_eq!(first.static_public_bytes(), second.static_public_bytes());
        assert_eq!(first.secret_bytes(), second.secret_bytes());
    }

    #[test]
    fn device_id_rejects_wrong_length() {
        assert!(DeviceId::from_slice(&[0u8; 15]).is_err());
    }
}
