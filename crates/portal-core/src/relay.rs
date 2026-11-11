//! Relay rendezvous protocol (client side and shared wire format).
//!
//! The relay is untrusted. It sees IP addresses, opaque mailbox IDs, timing,
//! and byte counts, and nothing else: after rendezvous it splices two TCP
//! streams, and the devices run the same Noise IK session over them as on a
//! LAN, so keys, names, and content never reach it.
//!
//! ```text
//! client -> relay  "PRLY" || v1 || op
//!   op 1 LISTEN   count(u8) || count * mailbox(32)     ; long-lived
//!   op 2 CONNECT  mailbox(32)
//!   op 3 ACCEPT   ticket(16)
//! relay -> client
//!   0x10 NOTIFY   mailbox(32) || ticket(16)             ; on LISTEN conns
//!   0x11 PING                                           ; keepalive
//!   0x20 OK                                             ; stream is spliced
//!   0x21 NOT_FOUND
//!   0x22 REFUSED
//! ```
//!
//! Mailbox IDs are derived from the X25519 secret shared by two paired
//! devices, the listener's device ID, and the current hour. They rotate
//! hourly and cannot be linked to a device by anyone else.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::identity::DeviceIdentity;
use crate::peers::StoredPeer;

pub const RELAY_MAGIC: &[u8; 4] = b"PRLY";
pub const RELAY_VERSION: u8 = 1;
pub const OP_LISTEN: u8 = 1;
pub const OP_CONNECT: u8 = 2;
pub const OP_ACCEPT: u8 = 3;
pub const MSG_NOTIFY: u8 = 0x10;
pub const MSG_PING: u8 = 0x11;
pub const MSG_OK: u8 = 0x20;
pub const MSG_NOT_FOUND: u8 = 0x21;
pub const MSG_REFUSED: u8 = 0x22;
pub const MAILBOX_LEN: usize = 32;
pub const TICKET_LEN: usize = 16;
pub const MAX_MAILBOXES: usize = 192;
pub const MAILBOX_PERIOD_SECS: u64 = 3600;

pub type Mailbox = [u8; MAILBOX_LEN];
pub type Ticket = [u8; TICKET_LEN];

/// The mailbox where `listener` can be reached by the peer it shares
/// `shared_secret` with, during period `period` (hours since the epoch).
pub fn mailbox_id(shared_secret: &[u8; 32], listener_dev_id: &[u8; 16], period: u64) -> Mailbox {
    let key = blake3::derive_key("portal relay mailbox v1", shared_secret);
    let mut input = [0u8; 24];
    input[..16].copy_from_slice(listener_dev_id);
    input[16..].copy_from_slice(&period.to_be_bytes());
    *blake3::keyed_hash(&key, &input).as_bytes()
}

pub fn period_at(unix_secs: u64) -> u64 {
    unix_secs / MAILBOX_PERIOD_SECS
}

/// Mailboxes this device listens on: previous, current, and next period for
/// every peer, so modest clock skew between devices still meets.
pub fn listen_mailboxes(identity: &DeviceIdentity, peers: &[StoredPeer], now: u64) -> Vec<Mailbox> {
    let period = period_at(now);
    let me = identity.dev_id();
    let mut out = Vec::with_capacity(peers.len() * 3);
    for peer in peers {
        let secret = identity.shared_secret(&peer.static_pub);
        for p in [period.saturating_sub(1), period, period + 1] {
            out.push(mailbox_id(&secret, me.as_bytes(), p));
        }
    }
    out.truncate(MAX_MAILBOXES);
    out
}

/// The mailbox to knock on to reach `peer` now.
pub fn connect_mailbox(identity: &DeviceIdentity, peer: &StoredPeer, now: u64) -> Mailbox {
    let secret = identity.shared_secret(&peer.static_pub);
    mailbox_id(&secret, &peer.dev_id, period_at(now))
}

fn preface(op: u8) -> [u8; 6] {
    let mut p = [0u8; 6];
    p[..4].copy_from_slice(RELAY_MAGIC);
    p[4] = RELAY_VERSION;
    p[5] = op;
    p
}

pub fn resolve(addr: &str) -> io::Result<SocketAddr> {
    addr.to_socket_addrs()?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "relay address did not resolve"))
}

fn dial(relay: &str, timeout: Duration) -> io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&resolve(relay)?, timeout)?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

fn expect_ok(stream: &mut TcpStream) -> io::Result<()> {
    let mut reply = [0u8; 1];
    stream.read_exact(&mut reply)?;
    match reply[0] {
        MSG_OK => Ok(()),
        MSG_NOT_FOUND => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "peer is not on the relay",
        )),
        _ => Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            "relay refused",
        )),
    }
}

/// Knocks on `mailbox`; on success the returned stream is spliced to the
/// listener and carries raw bytes.
pub fn connect_via(relay: &str, mailbox: &Mailbox, timeout: Duration) -> io::Result<TcpStream> {
    let mut stream = dial(relay, timeout)?;
    stream.set_read_timeout(Some(timeout * 6))?;
    let mut msg = preface(OP_CONNECT).to_vec();
    msg.extend_from_slice(mailbox);
    stream.write_all(&msg)?;
    expect_ok(&mut stream)?;
    stream.set_read_timeout(None)?;
    Ok(stream)
}

/// Answers a NOTIFY; on success the stream is spliced to the connector.
pub fn accept_via(relay: &str, ticket: &Ticket, timeout: Duration) -> io::Result<TcpStream> {
    let mut stream = dial(relay, timeout)?;
    stream.set_read_timeout(Some(timeout * 2))?;
    let mut msg = preface(OP_ACCEPT).to_vec();
    msg.extend_from_slice(ticket);
    stream.write_all(&msg)?;
    expect_ok(&mut stream)?;
    stream.set_read_timeout(None)?;
    Ok(stream)
}

/// A long-lived registration. Call [`Listening::next_notify`] in a loop.
pub struct Listening {
    stream: TcpStream,
    last_heard: std::time::Instant,
}

impl Listening {
    pub fn open(relay: &str, mailboxes: &[Mailbox], timeout: Duration) -> io::Result<Self> {
        if mailboxes.is_empty() || mailboxes.len() > MAX_MAILBOXES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "bad mailbox count",
            ));
        }
        let mut stream = dial(relay, timeout)?;
        let mut msg = preface(OP_LISTEN).to_vec();
        msg.push(mailboxes.len() as u8);
        for m in mailboxes {
            msg.extend_from_slice(m);
        }
        stream.write_all(&msg)?;
        // The relay pings every 30 s; silence for 90 s means it is gone.
        stream.set_read_timeout(Some(Duration::from_secs(90)))?;
        Ok(Self {
            stream,
            last_heard: std::time::Instant::now(),
        })
    }

    /// Blocks until someone knocks. Returns the ticket to accept with.
    pub fn next_notify(&mut self) -> io::Result<(Mailbox, Ticket)> {
        loop {
            if let Some(found) = self.next_event()? {
                return Ok(found);
            }
        }
    }

    /// Like [`Self::next_notify`] but returns `None` on each keepalive ping, so
    /// the caller can periodically refresh its registration.
    pub fn next_event(&mut self) -> io::Result<Option<(Mailbox, Ticket)>> {
        {
            let mut kind = [0u8; 1];
            self.stream.read_exact(&mut kind)?;
            self.last_heard = std::time::Instant::now();
            match kind[0] {
                MSG_PING => Ok(None),
                MSG_NOTIFY => {
                    let mut body = [0u8; MAILBOX_LEN + TICKET_LEN];
                    self.stream.read_exact(&mut body)?;
                    let mut mailbox = [0u8; MAILBOX_LEN];
                    let mut ticket = [0u8; TICKET_LEN];
                    mailbox.copy_from_slice(&body[..MAILBOX_LEN]);
                    ticket.copy_from_slice(&body[MAILBOX_LEN..]);
                    Ok(Some((mailbox, ticket)))
                }
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected relay message",
                )),
            }
        }
    }

    /// Makes [`Self::next_event`] return `WouldBlock`/`TimedOut` after
    /// `interval` without traffic, so callers can do housekeeping.
    pub fn set_poll_interval(&self, interval: Duration) {
        let _ = self.stream.set_read_timeout(Some(interval));
    }

    /// Time since the relay last sent anything (pings arrive every 30 s).
    pub fn silent_for(&self) -> Duration {
        self.last_heard.elapsed()
    }

    pub fn shutdown(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }

    pub fn try_clone_stream(&self) -> io::Result<TcpStream> {
        self.stream.try_clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(identity: &DeviceIdentity) -> StoredPeer {
        StoredPeer {
            dev_id: *identity.dev_id().as_bytes(),
            static_pub: identity.static_public_bytes(),
            name: "x".into(),
            paired_at: 0,
            auto_accept: false,
            lan: vec![],
        }
    }

    #[test]
    fn both_sides_derive_the_same_mailbox_and_outsiders_do_not() {
        let laptop = DeviceIdentity::generate();
        let phone = DeviceIdentity::generate();
        let stranger = DeviceIdentity::generate();
        let now = 1_800_000_000;

        let laptop_listens = listen_mailboxes(&laptop, &[stored(&phone)], now);
        let phone_knocks = connect_mailbox(&phone, &stored(&laptop), now);
        assert!(laptop_listens.contains(&phone_knocks));

        // Clock skew of up to an hour either way still meets.
        assert!(laptop_listens.contains(&connect_mailbox(&phone, &stored(&laptop), now + 3600)));
        assert!(laptop_listens.contains(&connect_mailbox(&phone, &stored(&laptop), now - 3600)));

        // Someone who knows both public keys but neither secret cannot.
        assert!(!laptop_listens.contains(&connect_mailbox(&stranger, &stored(&laptop), now)));

        // IDs rotate.
        assert_ne!(
            connect_mailbox(&phone, &stored(&laptop), now),
            connect_mailbox(&phone, &stored(&laptop), now + 2 * 3600)
        );
    }
}
