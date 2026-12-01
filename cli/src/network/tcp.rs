use std::{
    collections::VecDeque,
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream},
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::network::packet::{Flags, Tcp, TcpOut, tcp};

const DEFAULT_MSS: usize = 536;
const OUR_MSS: u16 = 1460;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RETRANSMIT: Duration = Duration::from_millis(800);
const MAX_RETRANSMITS: u32 = 40;
const IDLE_LIMIT: Duration = Duration::from_secs(600);
const LINGER: Duration = Duration::from_secs(2);
const PENDING_LIMIT: usize = 64 * 1024;
const TO_HOST_LIMIT: usize = 32 * 1024;
const READ_CHUNK: usize = 4096;
const PROBE_BYTES: usize = 1;

pub type Endpoint = (Ipv4Addr, u16);

enum Host {
    Connecting(Receiver<std::io::Result<TcpStream>>),
    Open(TcpStream),
    Closed,
}

pub struct Flow {
    guest: Endpoint,
    remote: Endpoint,
    host: Host,
    guest_next: u32,
    guest_window: usize,
    guest_mss: usize,
    isn: u32,
    syn_sent: bool,
    syn_acked: bool,
    send_base: u32,
    sent: usize,
    pending: VecDeque<u8>,
    to_host: Vec<u8>,
    host_eof: bool,
    write_shut: bool,
    guest_fin: bool,
    fin_sent: bool,
    fin_acked: bool,
    last_sent: Instant,
    last_activity: Instant,
    retransmits: u32,
    done_at: Option<Instant>,
}

fn initial_sequence(guest: Endpoint) -> u32 {
    let clock = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    clock ^ u32::from(guest.1).rotate_left(16) ^ u32::from(guest.0)
}

impl Flow {
    pub fn open(
        syn: &Tcp,
        guest: Endpoint,
        remote: Endpoint,
        host: SocketAddr,
        now: Instant,
    ) -> Flow {
        let (sender, receiver) = channel();
        thread::spawn(move || {
            let _ = sender.send(TcpStream::connect_timeout(&host, CONNECT_TIMEOUT));
        });
        let isn = initial_sequence(guest);
        Flow {
            guest,
            remote,
            host: Host::Connecting(receiver),
            guest_next: syn.sequence.wrapping_add(1),
            guest_window: usize::from(syn.window),
            guest_mss: syn.mss.map_or(DEFAULT_MSS, usize::from).max(1),
            isn,
            syn_sent: false,
            syn_acked: false,
            send_base: isn.wrapping_add(1),
            sent: 0,
            pending: VecDeque::new(),
            to_host: Vec::new(),
            host_eof: false,
            write_shut: false,
            guest_fin: false,
            fin_sent: false,
            fin_acked: false,
            last_sent: now,
            last_activity: now,
            retransmits: 0,
            done_at: None,
        }
    }

    fn window(&self) -> u16 {
        TO_HOST_LIMIT
            .saturating_sub(self.to_host.len())
            .min(usize::from(u16::MAX)) as u16
    }

    fn emit(&self, flags: Flags, sequence: u32, payload: &[u8], out: &mut Vec<Vec<u8>>) {
        out.push(tcp(&TcpOut {
            source: self.remote,
            destination: self.guest,
            sequence,
            acknowledgment: self.guest_next,
            flags,
            window: self.window(),
            mss: flags.syn.then_some(OUR_MSS),
            payload,
        }));
    }

    fn ack(&self, out: &mut Vec<Vec<u8>>) {
        let sequence = self.send_base.wrapping_add(self.sent as u32) + u32::from(self.fin_sent);
        self.emit(
            Flags {
                ack: true,
                ..Flags::default()
            },
            sequence,
            &[],
            out,
        );
    }

    fn reset(&mut self, out: &mut Vec<Vec<u8>>) {
        let sequence = self.send_base.wrapping_add(self.sent as u32);
        self.emit(
            Flags {
                rst: true,
                ack: true,
                ..Flags::default()
            },
            sequence,
            &[],
            out,
        );
        self.host = Host::Closed;
    }

    fn send_syn(&mut self, now: Instant, out: &mut Vec<Vec<u8>>) {
        self.emit(
            Flags {
                syn: true,
                ack: true,
                ..Flags::default()
            },
            self.isn,
            &[],
            out,
        );
        self.syn_sent = true;
        self.last_sent = now;
    }

    fn acknowledge(&mut self, acknowledgment: u32) {
        if !self.syn_acked {
            if self.syn_sent && acknowledgment == self.send_base {
                self.syn_acked = true;
                self.retransmits = 0;
            }
            return;
        }
        let advanced = acknowledgment.wrapping_sub(self.send_base) as usize;
        let limit = self.sent + usize::from(self.fin_sent);
        if advanced == 0 || advanced > limit {
            return;
        }
        let data = advanced.min(self.pending.len()).min(self.sent);
        self.pending.drain(..data);
        self.send_base = self.send_base.wrapping_add(data as u32);
        self.sent -= data;
        if self.fin_sent && advanced == limit && self.sent == 0 {
            self.fin_acked = true;
        }
        self.retransmits = 0;
    }

    pub fn segment(&mut self, segment: &Tcp, now: Instant, out: &mut Vec<Vec<u8>>) {
        self.last_activity = now;
        if segment.flags.rst {
            self.host = Host::Closed;
            self.done_at.get_or_insert(now);
            return;
        }
        if segment.flags.syn {
            if self.syn_sent && !self.syn_acked {
                self.send_syn(now, out);
            }
            return;
        }
        if segment.flags.ack {
            self.acknowledge(segment.acknowledgment);
            self.guest_window = usize::from(segment.window);
        }
        if segment.payload.is_empty() && !segment.flags.fin {
            return;
        }
        let offset = self.guest_next.wrapping_sub(segment.sequence) as usize;
        if offset <= segment.payload.len() && !self.guest_fin {
            let fresh = &segment.payload[offset..];
            let room = TO_HOST_LIMIT.saturating_sub(self.to_host.len());
            let taken = fresh.len().min(room);
            self.to_host.extend_from_slice(&fresh[..taken]);
            self.guest_next = self.guest_next.wrapping_add(taken as u32);
            if segment.flags.fin && taken == fresh.len() {
                self.guest_fin = true;
                self.guest_next = self.guest_next.wrapping_add(1);
            }
        }
        self.ack(out);
    }

    fn pump_host(&mut self, out: &mut Vec<Vec<u8>>) {
        let Host::Open(stream) = &mut self.host else {
            return;
        };
        let mut failed = false;
        while !self.to_host.is_empty() {
            match stream.write(&self.to_host) {
                Ok(0) => {
                    failed = true;
                    break;
                }
                Ok(written) => {
                    self.to_host.drain(..written);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
        if self.guest_fin && self.to_host.is_empty() && !self.write_shut {
            let _ = stream.shutdown(Shutdown::Write);
            self.write_shut = true;
        }
        let mut buffer = [0; READ_CHUNK];
        while !failed && !self.host_eof && self.pending.len() < PENDING_LIMIT {
            let wanted = READ_CHUNK.min(PENDING_LIMIT - self.pending.len());
            match stream.read(&mut buffer[..wanted]) {
                Ok(0) => self.host_eof = true,
                Ok(count) => self.pending.extend(&buffer[..count]),
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(_) => failed = true,
            }
        }
        if failed {
            self.reset(out);
        }
    }

    fn transmit(&mut self, now: Instant, out: &mut Vec<Vec<u8>>) {
        let mss = self.guest_mss;
        while self.sent < self.pending.len() && self.sent < self.guest_window {
            let count = mss
                .min(self.guest_window - self.sent)
                .min(self.pending.len() - self.sent);
            let payload: Vec<u8> = self
                .pending
                .range(self.sent..self.sent + count)
                .copied()
                .collect();
            let sequence = self.send_base.wrapping_add(self.sent as u32);
            self.emit(
                Flags {
                    ack: true,
                    psh: true,
                    ..Flags::default()
                },
                sequence,
                &payload,
                out,
            );
            self.sent += count;
            self.last_sent = now;
        }
        if self.host_eof && !self.fin_sent && self.sent == self.pending.len() {
            let sequence = self.send_base.wrapping_add(self.sent as u32);
            self.emit(
                Flags {
                    fin: true,
                    ack: true,
                    ..Flags::default()
                },
                sequence,
                &[],
                out,
            );
            self.fin_sent = true;
            self.last_sent = now;
        }
    }

    fn retransmit(&mut self, now: Instant, out: &mut Vec<Vec<u8>>) {
        let outstanding = self.sent > 0 || (self.fin_sent && !self.fin_acked);
        let probe = self.guest_window == 0 && !self.pending.is_empty();
        if now.duration_since(self.last_sent) < RETRANSMIT || !(outstanding || probe) {
            return;
        }
        self.retransmits += 1;
        if self.retransmits > MAX_RETRANSMITS {
            self.reset(out);
            return;
        }
        self.sent = 0;
        self.fin_sent = false;
        if probe {
            let payload: Vec<u8> = self.pending.iter().take(PROBE_BYTES).copied().collect();
            self.emit(
                Flags {
                    ack: true,
                    ..Flags::default()
                },
                self.send_base,
                &payload,
                out,
            );
            self.last_sent = now;
        }
    }

    pub fn poll(&mut self, now: Instant, out: &mut Vec<Vec<u8>>) {
        if let Host::Connecting(receiver) = &self.host {
            match receiver.try_recv() {
                Ok(Ok(stream)) => {
                    let ready = stream
                        .set_nonblocking(true)
                        .and_then(|()| stream.set_nodelay(true));
                    if ready.is_err() {
                        self.reset(out);
                        return;
                    }
                    self.host = Host::Open(stream);
                    self.send_syn(now, out);
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.emit(
                        Flags {
                            rst: true,
                            ack: true,
                            ..Flags::default()
                        },
                        0,
                        &[],
                        out,
                    );
                    self.host = Host::Closed;
                    self.done_at.get_or_insert(now);
                }
                Err(TryRecvError::Empty) => {}
            }
            return;
        }
        if !self.syn_acked {
            if self.syn_sent && now.duration_since(self.last_sent) >= RETRANSMIT {
                self.retransmits += 1;
                if self.retransmits > MAX_RETRANSMITS {
                    self.reset(out);
                } else {
                    self.send_syn(now, out);
                }
            }
            return;
        }
        self.pump_host(out);
        self.retransmit(now, out);
        self.transmit(now, out);
        let complete = self.fin_acked && self.guest_fin && self.to_host.is_empty();
        if complete || matches!(self.host, Host::Closed) {
            self.done_at.get_or_insert(now);
        }
    }

    pub fn finished(&self, now: Instant) -> bool {
        self.done_at
            .is_some_and(|done| now.duration_since(done) >= LINGER)
            || now.duration_since(self.last_activity) >= IDLE_LIMIT
    }
}
