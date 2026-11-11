//! Authenticated connections over any byte stream.
//!
//! Wire layout:
//!
//! ```text
//! preface  = "PRTL" || version(1) || mode(1)        ; plaintext
//! frame    = len(u32 BE) || bytes                    ; framing.rs limits
//! mode 1   = pairing: 3 XXpsk3 frames (pairing_flow) then envelopes
//! mode 2   = session: 2 IK frames then envelopes
//! ```
//!
//! After the handshake every frame carries one [`SecureSession`] envelope with
//! one [`Message`]. Sessions between paired devices use `Noise_IK`: the
//! connecting side already knows the listener's static key from the peer store,
//! and the listener only completes the handshake for a static key it has
//! paired with.

use std::io::{Read, Write};

use snow::{Builder, HandshakeState};
use zeroize::Zeroizing;

use crate::envelope::{EnvelopeError, SecureSession};
use crate::framing::MAX_FRAME_LEN;
use crate::handshake::MAX_HANDSHAKE_MESSAGE;
use crate::identity::DeviceIdentity;
use crate::pairing_flow::{PairingFlow, PairingFlowError};
use crate::peers::StoredPeer;
use crate::wire::{Message, WireError};

pub const MAGIC: &[u8; 4] = b"PRTL";
pub const CONN_VERSION: u8 = 1;
pub const SESSION_NOISE_PARAMS: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
pub const SESSION_PROLOGUE: &[u8] = b"portal/session/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Pairing = 1,
    Session = 2,
}

#[derive(Debug, thiserror::Error)]
pub enum ConnError {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a Portal connection")]
    BadPreface,
    #[error("unsupported connection version {0}")]
    Version(u8),
    #[error("frame too large")]
    FrameTooLarge,
    #[error("handshake failed: {0}")]
    Handshake(String),
    #[error("pairing: {0}")]
    Pairing(#[from] PairingFlowError),
    #[error("unknown or unpaired device")]
    UnknownPeer,
    #[error("envelope: {0}")]
    Envelope(#[from] EnvelopeError),
    #[error("wire: {0}")]
    Wire(#[from] WireError),
    #[error("unexpected message")]
    Unexpected,
    #[error("peer closed the connection")]
    Closed,
}

pub fn write_preface<S: Write>(stream: &mut S, mode: Mode) -> Result<(), ConnError> {
    let mut preface = [0u8; 6];
    preface[..4].copy_from_slice(MAGIC);
    preface[4] = CONN_VERSION;
    preface[5] = mode as u8;
    stream.write_all(&preface)?;
    Ok(())
}

pub fn read_preface<S: Read>(stream: &mut S) -> Result<Mode, ConnError> {
    let mut preface = [0u8; 6];
    stream.read_exact(&mut preface)?;
    if &preface[..4] != MAGIC {
        return Err(ConnError::BadPreface);
    }
    if preface[4] != CONN_VERSION {
        return Err(ConnError::Version(preface[4]));
    }
    match preface[5] {
        1 => Ok(Mode::Pairing),
        2 => Ok(Mode::Session),
        _ => Err(ConnError::BadPreface),
    }
}

pub fn write_frame<S: Write>(stream: &mut S, bytes: &[u8]) -> Result<(), ConnError> {
    if bytes.len() > MAX_FRAME_LEN {
        return Err(ConnError::FrameTooLarge);
    }
    let mut buf = Vec::with_capacity(4 + bytes.len());
    buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    buf.extend_from_slice(bytes);
    stream.write_all(&buf)?;
    stream.flush()?;
    Ok(())
}

/// Reads one frame, refusing oversized lengths before allocating.
pub fn read_frame<S: Read>(stream: &mut S, limit: usize) -> Result<Vec<u8>, ConnError> {
    let mut len = [0u8; 4];
    match stream.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Err(ConnError::Closed),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_be_bytes(len) as usize;
    if len > limit.min(MAX_FRAME_LEN) {
        return Err(ConnError::FrameTooLarge);
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

/// Identity of the device on the other end, as proven by the handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    pub dev_id: [u8; 16],
    pub static_pub: [u8; 32],
}

/// An established, authenticated message channel.
pub struct Connection<S: Read + Write> {
    stream: S,
    session: SecureSession,
    peer: PeerIdentity,
}

impl<S: Read + Write> Connection<S> {
    pub fn peer(&self) -> &PeerIdentity {
        &self.peer
    }

    pub fn stream(&self) -> &S {
        &self.stream
    }

    pub fn send(&mut self, message: &Message) -> Result<(), ConnError> {
        let plain = Zeroizing::new(message.encode()?);
        let sealed = self.session.seal(&plain)?;
        write_frame(&mut self.stream, &sealed)
    }

    pub fn recv(&mut self) -> Result<Message, ConnError> {
        let sealed = read_frame(&mut self.stream, crate::envelope::MAX_ENVELOPE_PAYLOAD + 64)?;
        let plain = Zeroizing::new(self.session.open(&sealed)?);
        Ok(Message::decode(&plain)?)
    }

    pub fn into_stream(self) -> S {
        self.stream
    }
}

// ---------------------------------------------------------------------------
// Pairing over a stream
// ---------------------------------------------------------------------------

/// Runs the three pairing handshake messages. On return the flow is waiting
/// for the user to confirm the SAS.
pub fn run_pairing_handshake<S: Read + Write>(
    stream: &mut S,
    flow: &mut PairingFlow,
) -> Result<(), ConnError> {
    use crate::handshake::PairingRole;
    let order: [bool; 3] = match flow.role() {
        PairingRole::Initiator => [true, false, true],
        PairingRole::Responder => [false, true, false],
    };
    for write in order {
        if write {
            let message = flow.write()?;
            write_frame(stream, &message)?;
        } else {
            let message = read_frame(stream, MAX_HANDSHAKE_MESSAGE)?;
            flow.read(&message)?;
        }
    }
    Ok(())
}

/// After the local user accepted the SAS: turns the pairing into a channel and
/// exchanges confirmations so both sides know the other user accepted too.
/// Returns the connection and the peer's announced name.
pub fn finish_pairing<S: Read + Write>(
    stream: S,
    flow: PairingFlow,
    local_name: &str,
) -> Result<(Connection<S>, String), ConnError> {
    let peer = flow
        .confirmed_peer()
        .ok_or(ConnError::Pairing(PairingFlowError::NotConfirmed))?;
    let peer = PeerIdentity {
        dev_id: peer.dev_id,
        static_pub: peer.static_pub,
    };
    let session = flow.into_session()?;
    let mut conn = Connection {
        stream,
        session,
        peer,
    };
    conn.send(&Message::PairingConfirmed {
        name: crate::wire::truncate_utf8(local_name, crate::wire::MAX_NAME_LEN),
    })?;
    match conn.recv()? {
        Message::PairingConfirmed { name } => Ok((conn, name)),
        Message::PairingRejected => Err(ConnError::Handshake(
            "the other device rejected the pairing".into(),
        )),
        _ => Err(ConnError::Unexpected),
    }
}

// ---------------------------------------------------------------------------
// Sessions between paired devices (Noise IK)
// ---------------------------------------------------------------------------

fn session_builder<'a>() -> Result<Builder<'a>, ConnError> {
    let params = SESSION_NOISE_PARAMS
        .parse()
        .map_err(|_| ConnError::Handshake("invalid noise params".into()))?;
    Ok(Builder::new(params).prologue(SESSION_PROLOGUE))
}

fn noise_err(error: snow::Error) -> ConnError {
    ConnError::Handshake(error.to_string())
}

fn finish_session<S: Read + Write>(
    stream: S,
    state: HandshakeState,
    peer: PeerIdentity,
) -> Result<Connection<S>, ConnError> {
    let transport = state.into_transport_mode().map_err(noise_err)?;
    Ok(Connection {
        stream,
        session: SecureSession::new(transport, 0),
        peer,
    })
}

/// Connects to a known peer. The caller has already written the preface.
pub fn session_initiator<S: Read + Write>(
    mut stream: S,
    identity: &DeviceIdentity,
    peer: &StoredPeer,
) -> Result<Connection<S>, ConnError> {
    let secret = Zeroizing::new(identity.secret_bytes());
    let mut state = session_builder()?
        .local_private_key(&secret[..])
        .remote_public_key(&peer.static_pub)
        .build_initiator()
        .map_err(noise_err)?;

    let mut buf = vec![0u8; MAX_HANDSHAKE_MESSAGE];
    let len = state
        .write_message(identity.dev_id().as_bytes(), &mut buf)
        .map_err(noise_err)?;
    write_frame(&mut stream, &buf[..len])?;

    let reply = read_frame(&mut stream, MAX_HANDSHAKE_MESSAGE)?;
    let mut payload = vec![0u8; MAX_HANDSHAKE_MESSAGE];
    let len = state
        .read_message(&reply, &mut payload)
        .map_err(noise_err)?;
    if payload[..len] != peer.dev_id {
        return Err(ConnError::UnknownPeer);
    }
    finish_session(
        stream,
        state,
        PeerIdentity {
            dev_id: peer.dev_id,
            static_pub: peer.static_pub,
        },
    )
}

/// Accepts a session. `lookup` maps the proven static key to a stored peer;
/// unknown keys abort before the responder sends anything.
pub fn session_responder<S: Read + Write>(
    mut stream: S,
    identity: &DeviceIdentity,
    lookup: impl Fn(&[u8; 32]) -> Option<StoredPeer>,
) -> Result<Connection<S>, ConnError> {
    let secret = Zeroizing::new(identity.secret_bytes());
    let mut state = session_builder()?
        .local_private_key(&secret[..])
        .build_responder()
        .map_err(noise_err)?;

    let first = read_frame(&mut stream, MAX_HANDSHAKE_MESSAGE)?;
    let mut payload = vec![0u8; MAX_HANDSHAKE_MESSAGE];
    let len = state
        .read_message(&first, &mut payload)
        .map_err(noise_err)?;
    let remote: [u8; 32] = state
        .get_remote_static()
        .and_then(|k| k.try_into().ok())
        .ok_or(ConnError::UnknownPeer)?;
    let peer = lookup(&remote).ok_or(ConnError::UnknownPeer)?;
    if payload[..len] != peer.dev_id {
        return Err(ConnError::UnknownPeer);
    }

    let mut buf = vec![0u8; MAX_HANDSHAKE_MESSAGE];
    let len = state
        .write_message(identity.dev_id().as_bytes(), &mut buf)
        .map_err(noise_err)?;
    write_frame(&mut stream, &buf[..len])?;
    finish_session(
        stream,
        state,
        PeerIdentity {
            dev_id: peer.dev_id,
            static_pub: peer.static_pub,
        },
    )
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    /// A connected TCP pair on loopback.
    pub fn tcp_pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client = TcpStream::connect(addr).unwrap();
        let (server, _) = listener.accept().unwrap();
        (client, server)
    }

    #[allow(dead_code)]
    pub fn assert_rw<S: Read + Write>(_: &S) {}
}

#[cfg(test)]
mod tests {
    use super::test_support::tcp_pair;
    use super::*;
    use crate::pairing::{PairingHints, PairingQr};
    use crate::replay::ReplayCache;
    use std::thread;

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

    #[test]
    fn preface_round_trip_and_rejection() {
        let mut buf = Vec::new();
        write_preface(&mut buf, Mode::Session).unwrap();
        assert_eq!(read_preface(&mut buf.as_slice()).unwrap(), Mode::Session);
        assert!(matches!(
            read_preface(&mut &b"HTTP/1"[..]),
            Err(ConnError::BadPreface)
        ));
    }

    #[test]
    fn pairing_over_tcp_then_confirmed_channel() {
        let windows = DeviceIdentity::generate();
        let phone = DeviceIdentity::generate();
        let now = 1_700_000_000;
        let qr = PairingQr::new(
            *windows.dev_id().as_bytes(),
            windows.static_public_bytes(),
            now + 120,
            PairingHints::default(),
        );
        let (client, server) = tcp_pair();

        let qr_for_windows = qr.clone();
        let windows_thread = thread::spawn(move || {
            let mut stream = server;
            let mut flow = PairingFlow::initiator(&windows, qr_for_windows, now).unwrap();
            run_pairing_handshake(&mut stream, &mut flow).unwrap();
            let sas = flow.sas().unwrap().to_string();
            flow.confirm(&sas).unwrap();
            let (mut conn, name) = finish_pairing(stream, flow, "Laptop").unwrap();
            assert_eq!(name, "Phone");
            assert_eq!(
                conn.recv().unwrap(),
                Message::Text {
                    id: 1,
                    text: "hi".into()
                }
            );
            sas
        });

        let mut stream = client;
        let mut cache = ReplayCache::new();
        let mut flow = PairingFlow::responder(&phone, qr, now, &mut cache).unwrap();
        run_pairing_handshake(&mut stream, &mut flow).unwrap();
        let sas = flow.sas().unwrap().to_string();
        flow.confirm(&sas).unwrap();
        let (mut conn, name) = finish_pairing(stream, flow, "Phone").unwrap();
        assert_eq!(name, "Laptop");
        conn.send(&Message::Text {
            id: 1,
            text: "hi".into(),
        })
        .unwrap();
        assert_eq!(windows_thread.join().unwrap(), sas);
    }

    #[test]
    fn ik_session_between_paired_devices() {
        let a = DeviceIdentity::generate();
        let b = DeviceIdentity::generate();
        let a_rec = stored(&a);
        let b_rec = stored(&b);
        let (client, server) = tcp_pair();

        let server_thread = thread::spawn(move || {
            let mut conn = session_responder(server, &b, |k| {
                (k == &a_rec.static_pub).then(|| a_rec.clone())
            })
            .unwrap();
            let msg = conn.recv().unwrap();
            conn.send(&Message::Pong).unwrap();
            msg
        });
        let mut conn = session_initiator(client, &a, &b_rec).unwrap();
        conn.send(&Message::Ping).unwrap();
        assert_eq!(conn.recv().unwrap(), Message::Pong);
        assert_eq!(server_thread.join().unwrap(), Message::Ping);
    }

    #[test]
    fn ik_session_refuses_unpaired_device() {
        let stranger = DeviceIdentity::generate();
        let b = DeviceIdentity::generate();
        let b_rec = stored(&b);
        let (client, server) = tcp_pair();
        let server_thread =
            thread::spawn(move || session_responder(server, &b, |_| None).err().unwrap());
        // The initiator's write succeeds; its read fails when the responder
        // drops the socket without answering.
        assert!(session_initiator(client, &stranger, &b_rec).is_err());
        assert!(matches!(
            server_thread.join().unwrap(),
            ConnError::UnknownPeer
        ));
    }

    #[test]
    fn ik_session_refuses_wrong_responder_key() {
        let a = DeviceIdentity::generate();
        let b = DeviceIdentity::generate();
        let impostor = DeviceIdentity::generate();
        let a_rec = stored(&a);
        // `a` believes it is talking to `b`, but `impostor` answers.
        let b_rec = stored(&b);
        let (client, server) = tcp_pair();
        let server_thread = thread::spawn(move || {
            session_responder(server, &impostor, |_| Some(a_rec.clone())).is_err()
        });
        assert!(session_initiator(client, &a, &b_rec).is_err());
        assert!(server_thread.join().unwrap());
    }
}
