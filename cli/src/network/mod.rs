pub mod bridge;
pub mod dhcp;
mod nat;
pub mod ntp;
pub mod offload;
pub mod packet;
mod tcp;
mod udp;

use std::{
    collections::VecDeque,
    net::Ipv4Addr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use cebox_core::peripherals::{SharedWire, WIRE_LIMIT};

use crate::network::bridge::{Bridge, BridgeOptions};

pub use nat::{DNS, GATEWAY, GATEWAY_MAC, GUEST, Nat, system_dns};

const POLL_INTERVAL: Duration = Duration::from_millis(1);
const ALIASES_VARIABLE: &str = "CEBOX_ALIASES";
const MAX_ALIASES: usize = 64;
const BACKLOG_LIMIT: usize = 1024;

pub type Alias = (Ipv4Addr, Ipv4Addr);

pub fn parse_alias(guest: &str, host: &str) -> Result<Alias, String> {
    let parse = |text: &str| {
        text.trim()
            .parse::<Ipv4Addr>()
            .map_err(|_| format!("{text} is not an IPv4 address"))
    };
    Ok((parse(guest)?, parse(host)?))
}

pub fn parse_aliases(text: &str) -> Result<Vec<Alias>, String> {
    let pairs: Vec<&str> = text
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter(|pair| !pair.is_empty())
        .collect();
    if pairs.len() > MAX_ALIASES {
        return Err(format!("at most {MAX_ALIASES} aliases are allowed"));
    }
    pairs
        .iter()
        .map(|pair| {
            let (guest, host) = pair
                .split_once('=')
                .ok_or_else(|| format!("{pair} is not guest=host"))?;
            parse_alias(guest, host)
        })
        .collect()
}

pub fn aliases_with_defaults(aliases: Vec<Alias>) -> Result<Vec<Alias>, String> {
    let mut all = match std::env::var(ALIASES_VARIABLE) {
        Ok(text) => {
            parse_aliases(&text).map_err(|reason| format!("{ALIASES_VARIABLE}: {reason}"))?
        }
        Err(_) => Vec::new(),
    };
    all.extend(aliases);
    Ok(all)
}

pub fn random_bytes(bytes: &mut [u8]) -> bool {
    getrandom::fill(bytes).is_ok()
}

pub enum Link {
    Nat(Vec<Alias>),
    Bridge(BridgeOptions),
}

enum Backend {
    Nat(Box<Nat>),
    Bridge(Bridge),
}

impl Backend {
    fn open(link: Link) -> Backend {
        match link {
            Link::Nat(aliases) => {
                let mut nat = Nat::new(system_dns());
                for (guest, host) in aliases {
                    nat.alias(guest, host);
                }
                Backend::Nat(Box::new(nat))
            }
            Link::Bridge(options) => Backend::Bridge(Bridge::new(options)),
        }
    }

    fn exchange(&mut self, outgoing: &[Vec<u8>]) -> Vec<Vec<u8>> {
        match self {
            Backend::Nat(nat) => {
                for frame in outgoing {
                    nat.handle(frame, Instant::now());
                }
                nat.poll(Instant::now());
                nat.take_frames()
            }
            Backend::Bridge(bridge) => {
                for frame in outgoing {
                    bridge.handle(frame);
                }
                bridge.poll();
                bridge.take_frames()
            }
        }
    }
}

pub struct Network {
    stop: Arc<AtomicBool>,
}

impl Network {
    pub fn start(wire: SharedWire) -> Network {
        Network::start_with(wire, Link::Nat(Vec::new()))
    }

    pub fn start_with(wire: SharedWire, link: Link) -> Network {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        if let Ok(mut wire) = wire.lock() {
            wire.capabilities = offload::CAPABILITIES;
        }
        thread::spawn(move || {
            let mut backend = Backend::open(link);
            let mut backlog: VecDeque<Vec<u8>> = VecDeque::new();
            while !stopping.load(Ordering::Relaxed) && Arc::strong_count(&wire) > 1 {
                let (outgoing, requests): (Vec<Vec<u8>>, Vec<Vec<u8>>) = match wire.lock() {
                    Ok(mut wire) => (
                        wire.from_calculator.drain(..).collect(),
                        wire.offload_requests.drain(..).collect(),
                    ),
                    Err(_) => return,
                };
                let replies: Vec<Vec<u8>> = requests
                    .iter()
                    .filter_map(|request| offload::reply(request))
                    .collect();
                if !replies.is_empty() {
                    let Ok(mut wire) = wire.lock() else {
                        return;
                    };
                    wire.offload_replies.extend(replies);
                }
                for frame in backend.exchange(&outgoing) {
                    if backlog.len() < BACKLOG_LIMIT {
                        backlog.push_back(frame);
                    }
                }
                if !backlog.is_empty() {
                    let Ok(mut wire) = wire.lock() else {
                        return;
                    };
                    let room = WIRE_LIMIT.saturating_sub(wire.to_calculator.len());
                    let count = room.min(backlog.len());
                    wire.to_calculator.extend(backlog.drain(..count));
                }
                thread::sleep(POLL_INTERVAL);
            }
        });
        Network { stop }
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_lists_accept_commas_and_spaces_and_reject_bad_pairs() {
        let local = Ipv4Addr::LOCALHOST;
        assert_eq!(
            parse_aliases(" 192.168.84.1=127.0.0.1,\n10.9.9.9=127.0.0.1 ").unwrap(),
            [
                (Ipv4Addr::new(192, 168, 84, 1), local),
                (Ipv4Addr::new(10, 9, 9, 9), local)
            ]
        );
        assert_eq!(parse_aliases("").unwrap(), []);
        assert!(parse_aliases("192.168.84.1").is_err());
        assert!(parse_aliases("192.168.84.1=localhost").is_err());
        assert!(parse_aliases(&"1.1.1.1=2.2.2.2 ".repeat(MAX_ALIASES + 1)).is_err());
    }
}
