use std::{
    io::ErrorKind,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

use crate::network::{packet::udp, tcp::Endpoint};

const IDLE_LIMIT: Duration = Duration::from_secs(120);
const DATAGRAM_LIMIT: usize = 1472;
const RECEIVE_BURST: usize = 32;

pub struct Flow {
    guest: Endpoint,
    remote: Endpoint,
    socket: UdpSocket,
    last_activity: Instant,
}

impl Flow {
    pub fn open(guest: Endpoint, remote: Endpoint, host: SocketAddr, now: Instant) -> Option<Flow> {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect(host).ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(Flow {
            guest,
            remote,
            socket,
            last_activity: now,
        })
    }

    pub fn send(&mut self, payload: &[u8], now: Instant) {
        self.last_activity = now;
        let _ = self.socket.send(payload);
    }

    pub fn poll(&mut self, now: Instant, out: &mut Vec<Vec<u8>>) {
        let mut buffer = [0; DATAGRAM_LIMIT];
        for _ in 0..RECEIVE_BURST {
            match self.socket.recv(&mut buffer) {
                Ok(count) => {
                    self.last_activity = now;
                    out.push(udp(self.remote, self.guest, &buffer[..count]));
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
    }

    pub fn finished(&self, now: Instant) -> bool {
        now.duration_since(self.last_activity) >= IDLE_LIMIT
    }
}
