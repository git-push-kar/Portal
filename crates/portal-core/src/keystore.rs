//! Platform-protected storage for device secrets.
//!
//! Secrets are never written in plaintext. A [`SecretProtector`] wraps each
//! secret with a platform key that never leaves the OS:
//!
//! - Windows: DPAPI, scoped to the current user ([`DpapiProtector`]).
//! - Android: an AES-GCM key held in the Android Keystore, implemented in
//!   Kotlin and passed in through the FFI layer.
//!
//! [`FileKeyStore`] stores the wrapped blobs as one file per device ID and is
//! shared by both platforms, so the on-disk layout and the failure behaviour
//! are the same everywhere.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::identity::STATIC_KEY_LEN;
use crate::identity::{DeviceId, DeviceIdentity, IdentityError, KeyStore, DEVICE_ID_LEN};

/// Bound into every protected blob so a blob from another purpose or another
/// application cannot be substituted for a device key.
pub const KEY_PURPOSE: &[u8] = b"portal/device-static-key/v1";
const KEY_FILE_EXT: &str = "key";
const DEVICE_ID_FILE: &str = "device_id";

#[derive(Debug, thiserror::Error)]
pub enum KeyStoreError {
    #[error("keystore I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("platform protection failed: {0}")]
    Protect(String),
    #[error("platform unprotection failed: {0}")]
    Unprotect(String),
    #[error("stored secret has the wrong length")]
    Corrupt,
}

/// Wraps and unwraps secrets with a key held by the operating system.
///
/// `purpose` must be authenticated by the implementation (DPAPI entropy, GCM
/// associated data), so a blob protected for one purpose fails to unwrap for
/// another.
pub trait SecretProtector: Send + Sync {
    fn protect(&self, purpose: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, KeyStoreError>;
    fn unprotect(&self, purpose: &[u8], blob: &[u8]) -> Result<Vec<u8>, KeyStoreError>;
}

impl<T: SecretProtector + ?Sized> SecretProtector for std::sync::Arc<T> {
    fn protect(&self, purpose: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        (**self).protect(purpose, plaintext)
    }

    fn unprotect(&self, purpose: &[u8], blob: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        (**self).unprotect(purpose, blob)
    }
}

pub struct FileKeyStore<P: SecretProtector> {
    dir: PathBuf,
    protector: P,
}

impl<P: SecretProtector> FileKeyStore<P> {
    pub fn new(dir: impl Into<PathBuf>, protector: P) -> Result<Self, KeyStoreError> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir, protector })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn key_path(&self, dev_id: &[u8; DEVICE_ID_LEN]) -> PathBuf {
        self.dir
            .join(format!("{}.{KEY_FILE_EXT}", hex::encode(dev_id)))
    }

    /// Returns this installation's device ID, creating and persisting one on
    /// first use. The ID is not secret; only the static key is protected.
    pub fn device_id(&self) -> Result<DeviceId, KeyStoreError> {
        let path = self.dir.join(DEVICE_ID_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => {
                let bytes = hex::decode(text.trim()).map_err(|_| KeyStoreError::Corrupt)?;
                DeviceId::from_slice(&bytes).map_err(|_| KeyStoreError::Corrupt)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let dev_id = DeviceId::generate();
                write_atomic(&path, dev_id.to_hex().as_bytes())?;
                Ok(dev_id)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Loads this installation's identity, creating it on first use.
    pub fn load_or_create_identity(&self) -> Result<DeviceIdentity, IdentityError> {
        let dev_id = self
            .device_id()
            .map_err(|e| IdentityError::KeyStore(e.to_string()))?;
        DeviceIdentity::load_or_create(self, dev_id)
    }
}

impl<P: SecretProtector> KeyStore for FileKeyStore<P> {
    type Error = KeyStoreError;

    fn load_device_secret(
        &self,
        dev_id: &[u8; DEVICE_ID_LEN],
    ) -> Result<Option<[u8; STATIC_KEY_LEN]>, Self::Error> {
        let blob = match fs::read(self.key_path(dev_id)) {
            Ok(blob) => blob,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let plaintext = Zeroizing::new(self.protector.unprotect(KEY_PURPOSE, &blob)?);
        let secret: [u8; STATIC_KEY_LEN] = plaintext
            .as_slice()
            .try_into()
            .map_err(|_| KeyStoreError::Corrupt)?;
        Ok(Some(secret))
    }

    fn store_device_secret(
        &self,
        dev_id: &[u8; DEVICE_ID_LEN],
        secret: &[u8; STATIC_KEY_LEN],
    ) -> Result<(), Self::Error> {
        let blob = self.protector.protect(KEY_PURPOSE, secret)?;
        write_atomic(&self.key_path(dev_id), &blob)?;
        Ok(())
    }

    fn delete_device_secret(&self, dev_id: &[u8; DEVICE_ID_LEN]) -> Result<(), Self::Error> {
        match fs::remove_file(self.key_path(dev_id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// Writes through a temporary file and renames it into place, so a crash
/// never leaves a truncated key file behind.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}

#[cfg(windows)]
pub use dpapi::DpapiProtector;

#[cfg(windows)]
mod dpapi {
    use super::{KeyStoreError, SecretProtector};
    use std::ptr;
    use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    /// DPAPI in the current-user scope. Blobs can only be unwrapped by the
    /// same Windows user account on the same machine (or a roaming profile).
    #[derive(Debug, Default, Clone, Copy)]
    pub struct DpapiProtector;

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        }
    }

    /// Copies a DPAPI output blob into a `Vec`, wipes it, and frees it.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let slice = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let bytes = slice.to_vec();
        zeroize::Zeroize::zeroize(slice);
        LocalFree(out.pbData as HLOCAL);
        bytes
    }

    impl SecretProtector for DpapiProtector {
        fn protect(&self, purpose: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
            let input = blob(plaintext);
            let entropy = blob(purpose);
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            // SAFETY: input/entropy point at live slices for the duration of
            // the call; `out` is allocated by DPAPI and released in `take`.
            let ok = unsafe {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    &entropy,
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 {
                return Err(KeyStoreError::Protect(
                    std::io::Error::last_os_error().to_string(),
                ));
            }
            Ok(unsafe { take(out) })
        }

        fn unprotect(&self, purpose: &[u8], blob_bytes: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
            let input = blob(blob_bytes);
            let entropy = blob(purpose);
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            // SAFETY: as in `protect`.
            let ok = unsafe {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    &entropy,
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 {
                return Err(KeyStoreError::Unprotect(
                    std::io::Error::last_os_error().to_string(),
                ));
            }
            Ok(unsafe { take(out) })
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// Test-only protector: XOR with a fixed pad plus a purpose tag. It is not
    /// secure; it only proves the store never writes the plaintext.
    pub struct TestProtector;

    impl SecretProtector for TestProtector {
        fn protect(&self, purpose: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
            let mut out = purpose.to_vec();
            out.extend(plaintext.iter().map(|b| b ^ 0xA5));
            Ok(out)
        }

        fn unprotect(&self, purpose: &[u8], blob: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
            let body = blob
                .strip_prefix(purpose)
                .ok_or_else(|| KeyStoreError::Unprotect("purpose mismatch".into()))?;
            Ok(body.iter().map(|b| b ^ 0xA5).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::TestProtector;
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portal-keystore-{name}-{}",
            hex::encode(DeviceId::generate().as_bytes())
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn identity_survives_reopen_and_is_not_stored_in_plaintext() {
        let dir = temp_dir("reopen");
        let first = FileKeyStore::new(&dir, TestProtector)
            .unwrap()
            .load_or_create_identity()
            .unwrap();
        let second = FileKeyStore::new(&dir, TestProtector)
            .unwrap()
            .load_or_create_identity()
            .unwrap();
        assert_eq!(first.dev_id(), second.dev_id());
        assert_eq!(first.static_public_bytes(), second.static_public_bytes());

        let key_file = dir.join(format!("{}.key", first.dev_id().to_hex()));
        let raw = fs::read(key_file).unwrap();
        let secret = first.secret_bytes();
        assert!(!raw.windows(secret.len()).any(|w| w == secret));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_blob_is_an_error_not_a_new_identity() {
        let dir = temp_dir("corrupt");
        let store = FileKeyStore::new(&dir, TestProtector).unwrap();
        let identity = store.load_or_create_identity().unwrap();
        fs::write(
            dir.join(format!("{}.key", identity.dev_id().to_hex())),
            b"garbage",
        )
        .unwrap();
        assert!(store.load_or_create_identity().is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn delete_removes_secret() {
        let dir = temp_dir("delete");
        let store = FileKeyStore::new(&dir, TestProtector).unwrap();
        let id = [7u8; DEVICE_ID_LEN];
        store.store_device_secret(&id, &[1u8; 32]).unwrap();
        assert!(store.load_device_secret(&id).unwrap().is_some());
        store.delete_device_secret(&id).unwrap();
        assert!(store.load_device_secret(&id).unwrap().is_none());
        store.delete_device_secret(&id).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trips_and_binds_purpose() {
        let protector = DpapiProtector;
        let blob = protector.protect(KEY_PURPOSE, &[9u8; 32]).unwrap();
        assert!(!blob.windows(32).any(|w| w == [9u8; 32]));
        assert_eq!(protector.unprotect(KEY_PURPOSE, &blob).unwrap(), [9u8; 32]);
        assert!(protector.unprotect(b"other purpose", &blob).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_backed_identity_persists() {
        let dir = temp_dir("dpapi");
        let first = FileKeyStore::new(&dir, DpapiProtector)
            .unwrap()
            .load_or_create_identity()
            .unwrap();
        let second = FileKeyStore::new(&dir, DpapiProtector)
            .unwrap()
            .load_or_create_identity()
            .unwrap();
        assert_eq!(first.secret_bytes(), second.secret_bytes());
        fs::remove_dir_all(dir).unwrap();
    }
}
