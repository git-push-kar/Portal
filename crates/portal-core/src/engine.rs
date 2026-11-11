//! File transfer over an authenticated [`Connection`].
//!
//! ```text
//! sender                          receiver
//!   Offer{items + BLAKE3}   ->
//!                           <-    Accept | Reject
//!   Chunk*                  ->    (contiguous, in item order)
//!                           <-    Complete{ok}
//! ```
//!
//! The receiver sanitizes every name before accepting, writes into a private
//! staging directory, verifies each item's BLAKE3 against the offer, and only
//! then moves files into the destination. Nothing is ever opened or executed;
//! risky names are flagged for the UI.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::conn::{ConnError, Connection};
use crate::handlers::{is_risky_name, sanitize_rel_path};
use crate::wire::{ContentKind, Message, OfferItem, CHUNK_DATA_LEN};

pub const STAGING_DIR: &str = ".portal-partial";

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error(transparent)]
    Conn(#[from] ConnError),
    #[error("I/O: {0}")]
    Io(#[from] io::Error),
    #[error("transfer rejected: {0}")]
    Rejected(String),
    #[error("integrity check failed: {0}")]
    Integrity(String),
    #[error("protocol violation: {0}")]
    Protocol(&'static str),
    #[error("unsafe item name: {0}")]
    InvalidName(String),
    #[error("transfer cancelled")]
    Cancelled,
    #[error("source changed while sending: {0}")]
    SourceChanged(String),
    #[error("nothing to send")]
    Empty,
}

/// Something that can be sent: a file on disk, or (on Android) a content URI
/// read through a foreign callback.
pub trait ItemSource: Send {
    /// Relative path using `/` separators.
    fn name(&self) -> String;
    fn size(&self) -> u64;
    fn mime(&self) -> Option<String> {
        None
    }
    fn open(&self) -> io::Result<Box<dyn Read + Send>>;
}

pub struct FileSource {
    path: PathBuf,
    name: String,
    size: u64,
}

impl ItemSource for FileSource {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn size(&self) -> u64 {
        self.size
    }

    fn open(&self) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(File::open(&self.path)?))
    }
}

/// Expands files and folders into sources. Folders keep their structure as
/// relative names; symlinks are not followed.
pub fn sources_from_paths(paths: &[PathBuf]) -> io::Result<Vec<Box<dyn ItemSource>>> {
    fn walk(path: &Path, rel: String, out: &mut Vec<Box<dyn ItemSource>>) -> io::Result<()> {
        let meta = fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() {
            return Ok(());
        }
        if meta.is_dir() {
            let mut entries: Vec<_> = fs::read_dir(path)?.collect::<Result<_, _>>()?;
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let child = entry.file_name().to_string_lossy().into_owned();
                walk(&entry.path(), format!("{rel}/{child}"), out)?;
            }
        } else if meta.is_file() {
            out.push(Box::new(FileSource {
                path: path.to_path_buf(),
                name: rel,
                size: meta.len(),
            }));
        }
        Ok(())
    }

    let mut out = Vec::new();
    for path in paths {
        let base = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no name"))?;
        walk(path, base, &mut out)?;
    }
    Ok(out)
}

const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "bmp", "avif",
];

pub fn kind_for(name: &str) -> ContentKind {
    match crate::handlers::extension(name) {
        Some(ext) if IMAGE_EXTENSIONS.contains(&ext.as_str()) => ContentKind::Image,
        _ => ContentKind::File,
    }
}

fn hash_source(source: &dyn ItemSource) -> Result<[u8; 32], TransferError> {
    let mut reader = source.open()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    if total != source.size() {
        return Err(TransferError::SourceChanged(source.name()));
    }
    Ok(*hasher.finalize().as_bytes())
}

/// Sends `sources` as one transfer. `progress(done, total)` reports bytes sent.
pub fn send_items<S: Read + Write>(
    conn: &mut Connection<S>,
    id: u64,
    sources: &[Box<dyn ItemSource>],
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), TransferError> {
    if sources.is_empty() {
        return Err(TransferError::Empty);
    }
    let mut items = Vec::with_capacity(sources.len());
    for source in sources {
        let name = source.name();
        items.push(OfferItem {
            kind: kind_for(&name),
            size: source.size(),
            mime: source.mime(),
            blake3: hash_source(source.as_ref())?,
            name,
        });
    }
    let total: u64 = items.iter().map(|i| i.size).sum();
    conn.send(&Message::Offer { id, items })?;

    match conn.recv()? {
        Message::Accept { id: a } if a == id => {}
        Message::Reject { id: r, reason } if r == id => {
            return Err(TransferError::Rejected(reason))
        }
        _ => return Err(TransferError::Protocol("expected accept or reject")),
    }

    let mut done = 0u64;
    progress(0, total);
    let mut buf = vec![0u8; CHUNK_DATA_LEN];
    for (index, source) in sources.iter().enumerate() {
        let mut reader = source.open()?;
        let mut offset = 0u64;
        while offset < source.size() {
            let want = ((source.size() - offset) as usize).min(CHUNK_DATA_LEN);
            let n = read_up_to(&mut reader, &mut buf[..want])?;
            if n == 0 {
                conn.send(&Message::Cancel { id })?;
                return Err(TransferError::SourceChanged(source.name()));
            }
            conn.send(&Message::Chunk {
                id,
                item: index as u32,
                offset,
                data: buf[..n].to_vec(),
            })?;
            offset += n as u64;
            done += n as u64;
            progress(done, total);
        }
    }

    match conn.recv()? {
        Message::Complete {
            id: c, ok: true, ..
        } if c == id => Ok(()),
        Message::Complete {
            id: c,
            ok: false,
            reason,
        } if c == id => Err(TransferError::Integrity(reason)),
        _ => Err(TransferError::Protocol("expected completion")),
    }
}

fn read_up_to(reader: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedItem {
    pub path: PathBuf,
    /// Sanitized relative name.
    pub name: String,
    pub size: u64,
    /// Executables, scripts, and double extensions: never auto-open.
    pub risky: bool,
}

/// Validates an offer's names. Returns the sanitized names or the reason to
/// reject.
pub fn sanitize_offer(items: &[OfferItem]) -> Result<Vec<String>, TransferError> {
    items
        .iter()
        .map(|item| {
            sanitize_rel_path(&item.name)
                .map_err(|e| TransferError::InvalidName(format!("{}: {e}", item.name)))
        })
        .collect()
}

/// Turns down an offer (the user declined, or nobody answered).
pub fn decline<S: Read + Write>(
    conn: &mut Connection<S>,
    id: u64,
    reason: &str,
) -> Result<(), TransferError> {
    conn.send(&Message::Reject {
        id,
        reason: crate::wire::truncate_utf8(reason, crate::wire::MAX_REASON_LEN),
    })?;
    Ok(())
}

/// Receives an already-read offer into `dest`. Call after deciding to accept.
pub fn receive_items<S: Read + Write>(
    conn: &mut Connection<S>,
    id: u64,
    items: &[OfferItem],
    dest: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<ReceivedItem>, TransferError> {
    let names = match sanitize_offer(items) {
        Ok(names) => names,
        Err(e) => {
            conn.send(&Message::Reject {
                id,
                reason: crate::wire::truncate_utf8(&e.to_string(), crate::wire::MAX_REASON_LEN),
            })?;
            return Err(e);
        }
    };

    fs::create_dir_all(dest)?;
    let staging = dest.join(STAGING_DIR).join(format!(
        "{id:016x}-{}",
        crate::identity::DeviceId::generate().to_hex()
    ));
    fs::create_dir_all(&staging)?;
    conn.send(&Message::Accept { id })?;

    let result = receive_into(conn, id, items, &staging, progress);
    let outcome = match result {
        Ok(()) => finalize(items, &names, &staging, dest),
        Err(e) => Err(e),
    };
    match &outcome {
        Ok(_) => conn.send(&Message::Complete {
            id,
            ok: true,
            reason: String::new(),
        })?,
        Err(TransferError::Cancelled) | Err(TransferError::Conn(_)) => {}
        Err(e) => {
            let _ = conn.send(&Message::Complete {
                id,
                ok: false,
                reason: crate::wire::truncate_utf8(&e.to_string(), crate::wire::MAX_REASON_LEN),
            });
        }
    }
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir(dest.join(STAGING_DIR));
    outcome
}

fn receive_into<S: Read + Write>(
    conn: &mut Connection<S>,
    id: u64,
    items: &[OfferItem],
    staging: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), TransferError> {
    let total: u64 = items.iter().map(|i| i.size).sum();
    let mut done = 0u64;
    progress(0, total);
    for (index, item) in items.iter().enumerate() {
        let mut file = File::create(staging.join(index.to_string()))?;
        let mut hasher = blake3::Hasher::new();
        let mut written = 0u64;
        while written < item.size {
            match conn.recv()? {
                Message::Chunk {
                    id: c,
                    item: i,
                    offset,
                    data,
                } if c == id && i as usize == index && offset == written => {
                    if written + data.len() as u64 > item.size {
                        return Err(TransferError::Protocol("chunk past end of item"));
                    }
                    file.write_all(&data)?;
                    hasher.update(&data);
                    written += data.len() as u64;
                    done += data.len() as u64;
                    progress(done, total);
                }
                Message::Cancel { id: c } if c == id => return Err(TransferError::Cancelled),
                _ => {
                    return Err(TransferError::Protocol(
                        "unexpected message during transfer",
                    ))
                }
            }
        }
        file.sync_all()?;
        if hasher.finalize().as_bytes() != &item.blake3 {
            return Err(TransferError::Integrity(format!(
                "item {index} does not match its fingerprint"
            )));
        }
    }
    Ok(())
}

fn finalize(
    items: &[OfferItem],
    names: &[String],
    staging: &Path,
    dest: &Path,
) -> Result<Vec<ReceivedItem>, TransferError> {
    let mut received = Vec::with_capacity(items.len());
    for (index, (item, name)) in items.iter().zip(names).enumerate() {
        let target = unique_path(&dest.join(name));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(staging.join(index.to_string()), &target)?;
        received.push(ReceivedItem {
            risky: is_risky_name(name),
            path: target,
            name: name.clone(),
            size: item.size,
        });
    }
    Ok(received)
}

/// `report.pdf` -> `report (1).pdf` -> `report (2).pdf` ... if taken.
pub fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 1.. {
        let candidate = path.with_file_name(format!("{stem} ({n}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conn::test_support::tcp_pair;
    use crate::conn::{session_initiator, session_responder};
    use crate::identity::DeviceIdentity;
    use crate::peers::StoredPeer;
    use std::thread;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portal-engine-{name}-{}",
            crate::identity::DeviceId::generate().to_hex()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn stored(identity: &DeviceIdentity) -> StoredPeer {
        StoredPeer {
            dev_id: *identity.dev_id().as_bytes(),
            static_pub: identity.static_public_bytes(),
            name: "peer".into(),
            paired_at: 0,
            auto_accept: false,
            lan: vec![],
        }
    }

    type Conn = Connection<std::net::TcpStream>;

    fn connected() -> (Conn, Conn) {
        let a = DeviceIdentity::generate();
        let b = DeviceIdentity::generate();
        let a_rec = stored(&a);
        let b_rec = stored(&b);
        let (client, server) = tcp_pair();
        let t =
            thread::spawn(move || session_responder(server, &b, |_| Some(a_rec.clone())).unwrap());
        let sender = session_initiator(client, &a, &b_rec).unwrap();
        (sender, t.join().unwrap())
    }

    struct Bytes(String, Vec<u8>);
    impl ItemSource for Bytes {
        fn name(&self) -> String {
            self.0.clone()
        }
        fn size(&self) -> u64 {
            self.1.len() as u64
        }
        fn open(&self) -> io::Result<Box<dyn Read + Send>> {
            Ok(Box::new(io::Cursor::new(self.1.clone())))
        }
    }

    fn receive_one(mut conn: Conn, dest: PathBuf) -> Result<Vec<ReceivedItem>, TransferError> {
        match conn.recv()? {
            Message::Offer { id, items } => {
                receive_items(&mut conn, id, &items, &dest, &mut |_, _| {})
            }
            _ => Err(TransferError::Protocol("expected offer")),
        }
    }

    #[test]
    fn folder_transfer_preserves_structure_and_verifies() {
        let src = temp("src");
        let dest = temp("dest");
        let folder = src.join("Photos");
        fs::create_dir_all(folder.join("trip")).unwrap();
        let big: Vec<u8> = (0..(CHUNK_DATA_LEN * 3 + 17))
            .map(|i| (i % 251) as u8)
            .collect();
        fs::write(folder.join("trip/beach.jpg"), &big).unwrap();
        fs::write(folder.join("notes.txt"), b"hello").unwrap();
        fs::write(folder.join("empty.bin"), b"").unwrap();
        fs::write(dest.join("existing.txt"), b"old").unwrap();
        fs::write(src.join("existing.txt"), b"new").unwrap();

        let (mut sender, receiver) = connected();
        let dest_clone = dest.clone();
        let rx = thread::spawn(move || receive_one(receiver, dest_clone));

        let sources = sources_from_paths(&[folder.clone(), src.join("existing.txt")]).unwrap();
        let mut last = (0, 0);
        send_items(&mut sender, 7, &sources, &mut |d, t| last = (d, t)).unwrap();
        let received = rx.join().unwrap().unwrap();

        assert_eq!(received.len(), 4);
        assert_eq!(last.0, last.1);
        assert_eq!(fs::read(dest.join("Photos/trip/beach.jpg")).unwrap(), big);
        assert_eq!(fs::read(dest.join("Photos/notes.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(dest.join("Photos/empty.bin")).unwrap(), b"");
        assert_eq!(fs::read(dest.join("existing.txt")).unwrap(), b"old");
        assert_eq!(fs::read(dest.join("existing (1).txt")).unwrap(), b"new");
        assert!(!dest.join(STAGING_DIR).exists());
        fs::remove_dir_all(src).unwrap();
        fs::remove_dir_all(dest).unwrap();
    }

    #[test]
    fn traversal_names_are_rejected_before_any_write() {
        let dest = temp("traversal");
        let (mut sender, receiver) = connected();
        let dest_clone = dest.clone();
        let rx = thread::spawn(move || receive_one(receiver, dest_clone));
        let sources: Vec<Box<dyn ItemSource>> =
            vec![Box::new(Bytes("../../evil.txt".into(), b"x".to_vec()))];
        let err = send_items(&mut sender, 1, &sources, &mut |_, _| {}).unwrap_err();
        assert!(matches!(err, TransferError::Rejected(_)), "{err}");
        assert!(matches!(
            rx.join().unwrap(),
            Err(TransferError::InvalidName(_))
        ));
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
        fs::remove_dir_all(dest).unwrap();
    }

    #[test]
    fn tampered_content_fails_integrity_and_leaves_nothing() {
        let dest = temp("tamper");
        let (mut sender, receiver) = connected();
        let dest_clone = dest.clone();
        let rx = thread::spawn(move || receive_one(receiver, dest_clone));

        // Offer one fingerprint, then send different bytes.
        sender
            .send(&Message::Offer {
                id: 3,
                items: vec![OfferItem {
                    name: "a.txt".into(),
                    size: 3,
                    mime: None,
                    blake3: *blake3::hash(b"abc").as_bytes(),
                    kind: ContentKind::File,
                }],
            })
            .unwrap();
        assert_eq!(sender.recv().unwrap(), Message::Accept { id: 3 });
        sender
            .send(&Message::Chunk {
                id: 3,
                item: 0,
                offset: 0,
                data: b"xyz".to_vec(),
            })
            .unwrap();
        assert!(matches!(
            sender.recv().unwrap(),
            Message::Complete { ok: false, .. }
        ));
        assert!(matches!(
            rx.join().unwrap(),
            Err(TransferError::Integrity(_))
        ));
        assert!(!dest.join("a.txt").exists());
        assert!(!dest.join(STAGING_DIR).exists());
        fs::remove_dir_all(dest).unwrap();
    }

    #[test]
    fn risky_files_are_flagged() {
        let dest = temp("risky");
        let (mut sender, receiver) = connected();
        let dest_clone = dest.clone();
        let rx = thread::spawn(move || receive_one(receiver, dest_clone));
        let sources: Vec<Box<dyn ItemSource>> =
            vec![Box::new(Bytes("setup.exe".into(), b"MZ".to_vec()))];
        send_items(&mut sender, 2, &sources, &mut |_, _| {}).unwrap();
        let received = rx.join().unwrap().unwrap();
        assert!(received[0].risky);
        fs::remove_dir_all(dest).unwrap();
    }
}
