//! `portal-relay [--listen ADDR]` — runs the rendezvous relay.
//!
//! Default address: 0.0.0.0:47200. The relay keeps no per-connection logs;
//! it prints aggregate counters once a minute.

use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::time::Duration;

use portal_relay::{Limits, Relay};

fn main() {
    let mut listen = "0.0.0.0:47200".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" => listen = args.next().expect("--listen needs an address"),
            "-h" | "--help" => {
                println!("usage: portal-relay [--listen ADDR]   (default 0.0.0.0:47200)");
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    let listener = TcpListener::bind(&listen).unwrap_or_else(|e| {
        eprintln!("cannot bind {listen}: {e}");
        std::process::exit(1);
    });
    println!(
        "portal-relay listening on {}",
        listener.local_addr().unwrap()
    );

    let relay = Relay::new(Limits::default());
    let stats = relay.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(60));
        println!(
            "splices={} bytes={} refused={}",
            stats.stats.splices.load(Ordering::Relaxed),
            stats.stats.bytes.load(Ordering::Relaxed),
            stats.stats.refused.load(Ordering::Relaxed),
        );
    });
    if let Err(e) = relay.serve(listener) {
        eprintln!("relay stopped: {e}");
        std::process::exit(1);
    }
}
