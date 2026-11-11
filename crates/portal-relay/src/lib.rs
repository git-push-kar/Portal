//! Portal relay: rendezvous by opaque mailbox ID, then a blind byte splice.
//!
//! The relay never sees keys or plaintext. Devices run their end-to-end Noise
//! session through the splice exactly as on a LAN. What the relay does see —
//! IPs, rotating mailbox IDs, timing, byte counts — is kept in memory only
//! and never logged per connection.
//!
//! Abuse controls: per-IP connection cap, bounded listeners/mailboxes and
//! pending connects, connect timeout, idle timeout, and a per-splice byte cap.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use portal_core::relay::{
    Mailbox, Ticket, MAILBOX_LEN, MAX_MAILBOXES, MSG_NOTIFY, MSG_NOT_FOUND, MSG_OK, MSG_PING,
    MSG_REFUSED, OP_ACCEPT, OP_CONNECT, OP_LISTEN, RELAY_MAGIC, RELAY_VERSION, TICKET_LEN,
};
use rand_core::RngCore;

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_conns_per_ip: usize,
    pub max_listeners: usize,
    pub max_pending: usize,
    pub connect_timeout: Duration,
    pub idle_timeout: Duration,
    pub max_splice_bytes: u64,
    pub ping_interval: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_conns_per_ip: 64,
            max_listeners: 10_000,
            max_pending: 1_000,
            connect_timeout: Duration::from_secs(15),
            idle_timeout: Duration::from_secs(300),
            max_splice_bytes: 8 * 1024 * 1024 * 1024,
            ping_interval: Duration::from_secs(30),
        }
    }
}

type Shared<T> = Arc<Mutex<T>>;

struct Pending {
    connector: TcpStream,
    since: Instant,
}

#[derive(Default)]
struct State {
    /// mailbox -> listener id
    mailboxes: HashMap<Mailbox, u64>,
    /// listener id -> (control stream, its mailboxes)
    listeners: HashMap<u64, (Shared<TcpStream>, Vec<Mailbox>)>,
    pending: HashMap<Ticket, Pending>,
    per_ip: HashMap<IpAddr, usize>,
}

/// Counters for operators; no per-connection detail.
#[derive(Default)]
pub struct Stats {
    pub splices: AtomicU64,
    pub bytes: AtomicU64,
    pub refused: AtomicU64,
}

pub struct Relay {
    state: Shared<State>,
    limits: Limits,
    next_id: AtomicU64,
    pub stats: Stats,
    stop: AtomicBool,
}

struct IpGuard {
    relay: Arc<Relay>,
    ip: IpAddr,
}

impl Drop for IpGuard {
    fn drop(&mut self) {
        let mut s = self.relay.lock();
        if let Some(n) = s.per_ip.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                s.per_ip.remove(&self.ip);
            }
        }
    }
}

impl Relay {
    pub fn new(limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            state: Arc::new(Mutex::new(State::default())),
            limits,
            next_id: AtomicU64::new(1),
            stats: Stats::default(),
            stop: AtomicBool::new(false),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Serves until [`Relay::stop`]. Returns the bound address via `bound`.
    pub fn serve(self: &Arc<Self>, listener: TcpListener) -> io::Result<()> {
        listener.set_nonblocking(true)?;
        let maintenance = self.clone();
        thread::spawn(move || maintenance.maintain());
        while !self.stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, addr)) => {
                    let relay = self.clone();
                    thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        relay.handle(stream, addr);
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(25))
                }
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
        Ok(())
    }

    fn admit(self: &Arc<Self>, ip: IpAddr) -> Option<IpGuard> {
        let mut s = self.lock();
        let n = s.per_ip.entry(ip).or_insert(0);
        if *n >= self.limits.max_conns_per_ip {
            return None;
        }
        *n += 1;
        Some(IpGuard {
            relay: self.clone(),
            ip,
        })
    }

    fn handle(self: &Arc<Self>, mut stream: TcpStream, addr: SocketAddr) {
        let Some(guard) = self.admit(addr.ip()) else {
            self.stats.refused.fetch_add(1, Ordering::Relaxed);
            let _ = stream.write_all(&[MSG_REFUSED]);
            return;
        };
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let mut preface = [0u8; 6];
        if stream.read_exact(&mut preface).is_err()
            || &preface[..4] != RELAY_MAGIC
            || preface[4] != RELAY_VERSION
        {
            return;
        }
        match preface[5] {
            OP_LISTEN => self.on_listen(stream, guard),
            OP_CONNECT => self.on_connect(stream, guard),
            OP_ACCEPT => self.on_accept(stream, guard),
            _ => {}
        }
    }

    fn on_listen(self: &Arc<Self>, mut stream: TcpStream, _guard: IpGuard) {
        let mut count = [0u8; 1];
        if stream.read_exact(&mut count).is_err() {
            return;
        }
        let count = count[0] as usize;
        if count == 0 || count > MAX_MAILBOXES {
            return;
        }
        let mut mailboxes = Vec::with_capacity(count);
        for _ in 0..count {
            let mut m = [0u8; MAILBOX_LEN];
            if stream.read_exact(&mut m).is_err() {
                return;
            }
            mailboxes.push(m);
        }
        let Ok(write_half) = stream.try_clone() else {
            return;
        };
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        {
            let mut s = self.lock();
            if s.listeners.len() >= self.limits.max_listeners {
                let _ = stream.write_all(&[MSG_REFUSED]);
                return;
            }
            for m in &mailboxes {
                // A newer registration for the same mailbox wins (reconnects).
                s.mailboxes.insert(*m, id);
            }
            s.listeners
                .insert(id, (Arc::new(Mutex::new(write_half)), mailboxes));
        }
        // Hold the connection until the client goes away. Clients never send
        // after registering, so any read result ends the registration.
        let _ = stream.set_read_timeout(None);
        let mut sink = [0u8; 1];
        let _ = stream.read(&mut sink);
        self.drop_listener(id);
    }

    fn drop_listener(&self, id: u64) {
        let mut s = self.lock();
        if let Some((_, mailboxes)) = s.listeners.remove(&id) {
            for m in mailboxes {
                if s.mailboxes.get(&m) == Some(&id) {
                    s.mailboxes.remove(&m);
                }
            }
        }
    }

    fn on_connect(self: &Arc<Self>, mut stream: TcpStream, guard: IpGuard) {
        let mut mailbox = [0u8; MAILBOX_LEN];
        if stream.read_exact(&mut mailbox).is_err() {
            return;
        }
        let mut ticket = [0u8; TICKET_LEN];
        rand_core::OsRng.fill_bytes(&mut ticket);

        let control = {
            let mut s = self.lock();
            let Some(control) = s
                .mailboxes
                .get(&mailbox)
                .and_then(|id| s.listeners.get(id))
                .map(|(c, _)| c.clone())
            else {
                drop(s);
                let _ = stream.write_all(&[MSG_NOT_FOUND]);
                return;
            };
            if s.pending.len() >= self.limits.max_pending {
                drop(s);
                let _ = stream.write_all(&[MSG_REFUSED]);
                return;
            }
            let Ok(connector) = stream.try_clone() else {
                return;
            };
            s.pending.insert(
                ticket,
                Pending {
                    connector,
                    since: Instant::now(),
                },
            );
            control
        };

        let mut notify = Vec::with_capacity(1 + MAILBOX_LEN + TICKET_LEN);
        notify.push(MSG_NOTIFY);
        notify.extend_from_slice(&mailbox);
        notify.extend_from_slice(&ticket);
        let sent = control
            .lock()
            .map(|mut c| c.write_all(&notify).is_ok())
            .unwrap_or(false);
        if !sent {
            if self.lock().pending.remove(&ticket).is_some() {
                let _ = stream.write_all(&[MSG_NOT_FOUND]);
            }
            return;
        }
        // The accept handler takes over the stream; keep the IP slot held
        // for the life of the splice by parking this thread until it ends.
        let _ = stream.set_read_timeout(None);
        let mut peek = [0u8; 1];
        let deadline = Instant::now() + self.limits.connect_timeout + Duration::from_secs(1);
        while Instant::now() < deadline && self.lock().pending.contains_key(&ticket) {
            thread::sleep(Duration::from_millis(20));
        }
        // Either spliced (stream now owned by splice threads) or timed out
        // (maintenance sent REFUSED). Wait for the socket to close.
        let _ = stream.set_read_timeout(Some(self.limits.idle_timeout));
        while matches!(stream.peek(&mut peek), Ok(n) if n > 0) {
            thread::sleep(Duration::from_millis(200));
        }
        drop(guard);
    }

    fn on_accept(self: &Arc<Self>, mut stream: TcpStream, _guard: IpGuard) {
        let mut ticket = [0u8; TICKET_LEN];
        if stream.read_exact(&mut ticket).is_err() {
            return;
        }
        let Some(pending) = self.lock().pending.remove(&ticket) else {
            let _ = stream.write_all(&[MSG_NOT_FOUND]);
            return;
        };
        let mut connector = pending.connector;
        if connector.write_all(&[MSG_OK]).is_err() || stream.write_all(&[MSG_OK]).is_err() {
            return;
        }
        self.stats.splices.fetch_add(1, Ordering::Relaxed);
        self.splice(connector, stream);
    }

    fn splice(self: &Arc<Self>, a: TcpStream, b: TcpStream) {
        for s in [&a, &b] {
            let _ = s.set_read_timeout(Some(self.limits.idle_timeout));
        }
        let (Ok(a2), Ok(b2)) = (a.try_clone(), b.try_clone()) else {
            return;
        };
        let cap = self.limits.max_splice_bytes;
        let relay = self.clone();
        let forward = thread::spawn(move || pump(a, b2, cap, &relay));
        let relay = self.clone();
        pump(b, a2, cap, &relay);
        let _ = forward.join();
    }

    fn maintain(self: Arc<Self>) {
        let mut last_ping = Instant::now();
        while !self.stop.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(250));
            // Expire connects nobody accepted.
            let expired: Vec<Pending> = {
                let mut s = self.lock();
                let stale: Vec<Ticket> = s
                    .pending
                    .iter()
                    .filter(|(_, p)| p.since.elapsed() > self.limits.connect_timeout)
                    .map(|(t, _)| *t)
                    .collect();
                stale.iter().filter_map(|t| s.pending.remove(t)).collect()
            };
            for mut p in expired {
                let _ = p.connector.write_all(&[MSG_NOT_FOUND]);
                let _ = p.connector.shutdown(Shutdown::Both);
            }
            if last_ping.elapsed() >= self.limits.ping_interval {
                last_ping = Instant::now();
                let controls: Vec<(u64, Shared<TcpStream>)> = self
                    .lock()
                    .listeners
                    .iter()
                    .map(|(id, (c, _))| (*id, c.clone()))
                    .collect();
                for (id, control) in controls {
                    let ok = control
                        .lock()
                        .map(|mut c| c.write_all(&[MSG_PING]).is_ok())
                        .unwrap_or(false);
                    if !ok {
                        self.drop_listener(id);
                    }
                }
            }
        }
    }
}

fn pump(mut from: TcpStream, mut to: TcpStream, cap: u64, relay: &Relay) {
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        total += n as u64;
        if total > cap || to.write_all(&buf[..n]).is_err() {
            break;
        }
        relay.stats.bytes.fetch_add(n as u64, Ordering::Relaxed);
    }
    let _ = to.shutdown(Shutdown::Both);
    let _ = from.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;
    use portal_core::relay::{accept_via, connect_via, Listening};

    fn start(limits: Limits) -> (Arc<Relay>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let relay = Relay::new(limits);
        let r = relay.clone();
        thread::spawn(move || r.serve(listener));
        (relay, addr)
    }

    #[test]
    fn rendezvous_then_blind_splice() {
        let (relay, addr) = start(Limits::default());
        let mailbox = [7u8; 32];
        let mut listening = Listening::open(&addr, &[mailbox], Duration::from_secs(2)).unwrap();

        let addr2 = addr.clone();
        let knock = thread::spawn(move || {
            let mut s = connect_via(&addr2, &mailbox, Duration::from_secs(2)).unwrap();
            s.write_all(b"ping through relay").unwrap();
            let mut back = [0u8; 4];
            s.read_exact(&mut back).unwrap();
            back
        });

        let (got_mailbox, ticket) = listening.next_notify().unwrap();
        assert_eq!(got_mailbox, mailbox);
        let mut s = accept_via(&addr, &ticket, Duration::from_secs(2)).unwrap();
        let mut buf = [0u8; 18];
        s.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ping through relay");
        s.write_all(b"pong").unwrap();
        assert_eq!(&knock.join().unwrap(), b"pong");
        assert_eq!(relay.stats.splices.load(Ordering::Relaxed), 1);
        relay.stop();
    }

    #[test]
    fn unknown_mailbox_and_tickets_are_refused() {
        let (relay, addr) = start(Limits::default());
        let err = connect_via(&addr, &[1u8; 32], Duration::from_secs(2)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        let err = accept_via(&addr, &[9u8; 16], Duration::from_secs(2)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        relay.stop();
    }

    #[test]
    fn unanswered_connect_times_out() {
        let (relay, addr) = start(Limits {
            connect_timeout: Duration::from_millis(300),
            ..Limits::default()
        });
        let mailbox = [3u8; 32];
        let _listening = Listening::open(&addr, &[mailbox], Duration::from_secs(2)).unwrap();
        thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        let err = connect_via(&addr, &mailbox, Duration::from_secs(2)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(started.elapsed() < Duration::from_secs(3));
        relay.stop();
    }

    #[test]
    fn per_ip_cap_is_enforced() {
        let (relay, addr) = start(Limits {
            max_conns_per_ip: 2,
            ..Limits::default()
        });
        let _a = Listening::open(&addr, &[[1u8; 32]], Duration::from_secs(2)).unwrap();
        let _b = Listening::open(&addr, &[[2u8; 32]], Duration::from_secs(2)).unwrap();
        thread::sleep(Duration::from_millis(150));
        let err = connect_via(&addr, &[1u8; 32], Duration::from_secs(2)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::ConnectionRefused);
        assert!(relay.stats.refused.load(Ordering::Relaxed) >= 1);
        relay.stop();
    }
}
