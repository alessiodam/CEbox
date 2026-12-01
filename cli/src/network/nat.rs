use std::{
    collections::HashMap,
    fs,
    net::{Ipv4Addr, SocketAddr},
    time::{Instant, SystemTime},
};

use crate::network::{
    dhcp, ntp,
    packet::{
        ArpRequest, BROADCAST_MAC, ETHERTYPE_ARP, ETHERTYPE_IPV4, Flags, Ipv4, MAC_SIZE,
        PROTOCOL_ICMP, PROTOCOL_TCP, PROTOCOL_UDP, TcpOut, arp_reply, checksum, ethernet, ipv4,
        parse_arp_request, parse_ethernet, parse_ipv4, parse_tcp, parse_udp, tcp,
        transport_checksum_ok, udp,
    },
    tcp::{self as tcp_flow, Endpoint},
    udp as udp_flow,
};

pub const GATEWAY: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
pub const DNS: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 3);
pub const GUEST: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
pub const GATEWAY_MAC: [u8; MAC_SIZE] = [0x52, 0x55, 0x0A, 0x00, 0x02, 0x02];
const RESOLV_CONF: &str = "/etc/resolv.conf";
const DNS_PORT: u16 = 53;
const ICMP_ECHO_REQUEST: u8 = 8;
const ICMP_ECHO_REPLY: u8 = 0;
const ICMP_HEADER: usize = 8;
const GROUP_BIT: u8 = 0x01;

pub fn system_dns() -> Option<Ipv4Addr> {
    let text = fs::read_to_string(RESOLV_CONF).ok()?;
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some("nameserver"))
            .then(|| words.next()?.parse::<Ipv4Addr>().ok())
            .flatten()
    })
}

pub struct Nat {
    guest_mac: Option<[u8; MAC_SIZE]>,
    dns_server: Option<Ipv4Addr>,
    aliases: Vec<(Ipv4Addr, Ipv4Addr)>,
    tcp: HashMap<(u16, Endpoint), tcp_flow::Flow>,
    udp: HashMap<(u16, Endpoint), udp_flow::Flow>,
    packets: Vec<Vec<u8>>,
    frames: Vec<Vec<u8>>,
}

impl Nat {
    pub fn new(dns_server: Option<Ipv4Addr>) -> Nat {
        Nat {
            guest_mac: None,
            dns_server,
            aliases: Vec::new(),
            tcp: HashMap::new(),
            udp: HashMap::new(),
            packets: Vec::new(),
            frames: Vec::new(),
        }
    }

    pub fn alias(&mut self, guest_address: Ipv4Addr, host_address: Ipv4Addr) {
        self.aliases.retain(|(from, _)| *from != guest_address);
        self.aliases.push((guest_address, host_address));
    }

    fn host_address(&self, remote: Endpoint) -> Option<SocketAddr> {
        let (address, port) = remote;
        if let Some((_, host)) = self.aliases.iter().find(|(from, _)| *from == address) {
            return Some(SocketAddr::from((*host, port)));
        }
        let host = match address {
            GATEWAY => Ipv4Addr::LOCALHOST,
            DNS if port == DNS_PORT => self.dns_server?,
            DNS => return None,
            _ if address.is_broadcast() || address.is_multicast() || address.is_unspecified() => {
                return None;
            }
            _ => address,
        };
        Some(SocketAddr::from((host, port)))
    }

    pub fn handle(&mut self, frame: &[u8], now: Instant) {
        let Some(ethernet) = parse_ethernet(frame) else {
            return;
        };
        let group = ethernet.destination[0] & GROUP_BIT != 0;
        if !group && ethernet.destination != GATEWAY_MAC {
            return;
        }
        if ethernet.source[0] & GROUP_BIT == 0 {
            self.guest_mac = Some(ethernet.source);
        }
        match ethernet.ethertype {
            ETHERTYPE_ARP => {
                if let Some(request) = parse_arp_request(ethernet.payload) {
                    self.arp(&request);
                }
            }
            ETHERTYPE_IPV4 => {
                if let Some(packet) = parse_ipv4(ethernet.payload)
                    && transport_checksum_ok(&packet)
                {
                    self.ipv4(&packet, now);
                }
            }
            _ => {}
        }
    }

    fn arp(&mut self, request: &ArpRequest) {
        if request.target_ip == GATEWAY || request.target_ip == DNS {
            self.frames.push(arp_reply(request, GATEWAY_MAC));
        }
    }

    fn ipv4(&mut self, packet: &Ipv4, now: Instant) {
        match packet.protocol {
            PROTOCOL_UDP => self.udp(packet, now),
            PROTOCOL_TCP => self.tcp(packet, now),
            PROTOCOL_ICMP => self.icmp(packet),
            _ => {}
        }
    }

    fn udp(&mut self, packet: &Ipv4, now: Instant) {
        let Some(datagram) = parse_udp(packet.payload) else {
            return;
        };
        if datagram.destination_port == dhcp::SERVER_PORT {
            let addresses = dhcp::Addresses {
                server: GATEWAY,
                client: GUEST,
                dns: DNS,
            };
            if let Some(reply) = dhcp::reply(datagram.payload, &addresses) {
                let client = dhcp::client_mac(&reply).unwrap_or(BROADCAST_MAC);
                let packet = udp(
                    (GATEWAY, dhcp::SERVER_PORT),
                    (Ipv4Addr::BROADCAST, dhcp::CLIENT_PORT),
                    &reply,
                );
                self.frames
                    .push(ethernet(client, GATEWAY_MAC, ETHERTYPE_IPV4, &packet));
            }
            return;
        }
        let guest = (packet.source, datagram.source_port);
        let remote = (packet.destination, datagram.destination_port);
        if remote == (GATEWAY, ntp::PORT) {
            if let Some(reply) = ntp::reply(datagram.payload, SystemTime::now()) {
                self.packets.push(udp(remote, guest, &reply));
            }
            return;
        }
        let key = (guest.1, remote);
        if !self.udp.contains_key(&key) {
            let Some(host) = self.host_address(remote) else {
                return;
            };
            let Some(flow) = udp_flow::Flow::open(guest, remote, host, now) else {
                return;
            };
            self.udp.insert(key, flow);
        }
        if let Some(flow) = self.udp.get_mut(&key) {
            flow.send(datagram.payload, now);
        }
    }

    fn refuse(&mut self, packet: &Ipv4, segment: &crate::network::packet::Tcp) {
        let length = segment.payload.len() as u32
            + u32::from(segment.flags.syn)
            + u32::from(segment.flags.fin);
        let (sequence, acknowledgment) = if segment.flags.ack {
            (segment.acknowledgment, 0)
        } else {
            (0, segment.sequence.wrapping_add(length))
        };
        self.packets.push(tcp(&TcpOut {
            source: (packet.destination, segment.destination_port),
            destination: (packet.source, segment.source_port),
            sequence,
            acknowledgment,
            flags: Flags {
                rst: true,
                ack: !segment.flags.ack,
                ..Flags::default()
            },
            window: 0,
            mss: None,
            payload: &[],
        }));
    }

    fn tcp(&mut self, packet: &Ipv4, now: Instant) {
        let Some(segment) = parse_tcp(packet.payload) else {
            return;
        };
        let guest = (packet.source, segment.source_port);
        let remote = (packet.destination, segment.destination_port);
        let key = (guest.1, remote);
        if let Some(flow) = self.tcp.get_mut(&key) {
            flow.segment(&segment, now, &mut self.packets);
            return;
        }
        if segment.flags.rst {
            return;
        }
        let opening = segment.flags.syn && !segment.flags.ack;
        match self.host_address(remote).filter(|_| opening) {
            Some(host) => {
                let flow = tcp_flow::Flow::open(&segment, guest, remote, host, now);
                self.tcp.insert(key, flow);
            }
            None => self.refuse(packet, &segment),
        }
    }

    fn icmp(&mut self, packet: &Ipv4) {
        let message = packet.payload;
        let local = packet.destination == GATEWAY || packet.destination == DNS;
        if !local
            || message.len() < ICMP_HEADER
            || message[0] != ICMP_ECHO_REQUEST
            || checksum(&[message]) != 0
        {
            return;
        }
        let mut reply = message.to_vec();
        reply[0] = ICMP_ECHO_REPLY;
        reply[2..4].copy_from_slice(&[0, 0]);
        let sum = checksum(&[&reply]);
        reply[2..4].copy_from_slice(&sum.to_be_bytes());
        self.packets.push(ipv4(
            packet.destination,
            packet.source,
            PROTOCOL_ICMP,
            &reply,
        ));
    }

    pub fn poll(&mut self, now: Instant) {
        for flow in self.tcp.values_mut() {
            flow.poll(now, &mut self.packets);
        }
        for flow in self.udp.values_mut() {
            flow.poll(now, &mut self.packets);
        }
        self.tcp.retain(|_, flow| !flow.finished(now));
        self.udp.retain(|_, flow| !flow.finished(now));
    }

    pub fn take_frames(&mut self) -> Vec<Vec<u8>> {
        let destination = self.guest_mac.unwrap_or(BROADCAST_MAC);
        let packets = std::mem::take(&mut self.packets);
        self.frames.extend(
            packets
                .iter()
                .map(|packet| ethernet(destination, GATEWAY_MAC, ETHERTYPE_IPV4, packet)),
        );
        std::mem::take(&mut self.frames)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::{TcpListener, UdpSocket},
        time::Duration,
    };

    use super::*;

    const GUEST_MAC: [u8; MAC_SIZE] = [0x02, 0, 0, 0, 0, 0x15];
    const GUEST_PORT: u16 = 49_152;
    const WAIT: Duration = Duration::from_secs(5);

    fn frame(packet: &[u8]) -> Vec<u8> {
        ethernet(GATEWAY_MAC, GUEST_MAC, ETHERTYPE_IPV4, packet)
    }

    fn guest_tcp(
        port: u16,
        sequence: u32,
        acknowledgment: u32,
        flags: Flags,
        payload: &[u8],
    ) -> Vec<u8> {
        frame(&tcp(&TcpOut {
            source: (GUEST, GUEST_PORT),
            destination: (GATEWAY, port),
            sequence,
            acknowledgment,
            flags,
            window: 4096,
            mss: flags.syn.then_some(536),
            payload,
        }))
    }

    fn wait_for_tcp(
        nat: &mut Nat,
        wanted: impl Fn(&crate::network::packet::Tcp) -> bool,
    ) -> (u32, u32, Vec<u8>) {
        let start = Instant::now();
        while start.elapsed() < WAIT {
            nat.poll(Instant::now());
            for frame in nat.take_frames() {
                let ethernet = parse_ethernet(&frame).unwrap();
                assert_eq!(ethernet.destination, GUEST_MAC);
                let ip = parse_ipv4(ethernet.payload).unwrap();
                assert!(transport_checksum_ok(&ip));
                let segment = parse_tcp(ip.payload).unwrap();
                if wanted(&segment) {
                    return (
                        segment.sequence,
                        segment.acknowledgment,
                        segment.payload.to_vec(),
                    );
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("no matching segment");
    }

    #[test]
    fn a_guest_tcp_connection_to_the_gateway_reaches_a_host_server_and_back() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut nat = Nat::new(None);
        let syn = Flags {
            syn: true,
            ..Flags::default()
        };
        nat.handle(&guest_tcp(port, 100, 0, syn, &[]), Instant::now());
        let (server_isn, acknowledged, _) =
            wait_for_tcp(&mut nat, |segment| segment.flags.syn && segment.flags.ack);
        assert_eq!(acknowledged, 101);
        let ack = Flags {
            ack: true,
            ..Flags::default()
        };
        let next = server_isn.wrapping_add(1);
        nat.handle(&guest_tcp(port, 101, next, ack, &[]), Instant::now());
        nat.handle(
            &guest_tcp(port, 101, next, Flags { psh: true, ..ack }, b"ping"),
            Instant::now(),
        );
        let (mut accepted, _) = listener.accept().unwrap();
        accepted.set_read_timeout(Some(WAIT)).unwrap();
        let mut received = [0; 4];
        let start = Instant::now();
        while start.elapsed() < WAIT {
            nat.poll(Instant::now());
            let _ = nat.take_frames();
            if accepted.read_exact(&mut received).is_ok() {
                break;
            }
        }
        assert_eq!(&received, b"ping");
        accepted.write_all(b"pong").unwrap();
        drop(accepted);
        let (sequence, _, payload) = wait_for_tcp(&mut nat, |segment| !segment.payload.is_empty());
        assert_eq!((sequence, payload.as_slice()), (next, b"pong".as_slice()));
        let (fin_sequence, _, _) = wait_for_tcp(&mut nat, |segment| segment.flags.fin);
        assert_eq!(fin_sequence, next.wrapping_add(4));
    }

    #[test]
    fn connections_to_closed_ports_are_reset() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let mut nat = Nat::new(None);
        let syn = Flags {
            syn: true,
            ..Flags::default()
        };
        nat.handle(&guest_tcp(port, 7, 0, syn, &[]), Instant::now());
        wait_for_tcp(&mut nat, |segment| segment.flags.rst);
    }

    #[test]
    fn udp_reaches_a_host_socket_and_replies_come_back() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        server.set_read_timeout(Some(WAIT)).unwrap();
        let port = server.local_addr().unwrap().port();
        let mut nat = Nat::new(None);
        let packet = udp((GUEST, GUEST_PORT), (GATEWAY, port), b"hello");
        nat.handle(&frame(&packet), Instant::now());
        let mut buffer = [0; 16];
        let (count, peer) = server.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..count], b"hello");
        server.send_to(b"world", peer).unwrap();
        let start = Instant::now();
        while start.elapsed() < WAIT {
            nat.poll(Instant::now());
            if let Some(frame) = nat.take_frames().first() {
                let ip = parse_ipv4(parse_ethernet(frame).unwrap().payload).unwrap();
                let datagram = parse_udp(ip.payload).unwrap();
                assert_eq!((ip.source, datagram.source_port), (GATEWAY, port));
                assert_eq!(datagram.payload, b"world");
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("no reply");
    }

    #[test]
    fn aliases_send_a_guest_address_to_a_host_address() {
        let mut nat = Nat::new(None);
        let virtual_host = Ipv4Addr::new(192, 168, 84, 1);
        assert_eq!(
            nat.host_address((virtual_host, 8080)),
            Some(SocketAddr::from((virtual_host, 8080)))
        );
        nat.alias(virtual_host, Ipv4Addr::LOCALHOST);
        nat.alias(virtual_host, Ipv4Addr::new(127, 0, 0, 2));
        assert_eq!(
            nat.host_address((virtual_host, 8080)),
            Some(SocketAddr::from(([127, 0, 0, 2], 8080)))
        );
        assert_eq!(
            nat.host_address((GATEWAY, 80)),
            Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 80)))
        );
    }

    #[test]
    fn the_gateway_answers_arp_and_ping() {
        let mut nat = Nat::new(None);
        let mut arp = Vec::new();
        arp.extend_from_slice(&[0, 1, 8, 0, 6, 4, 0, 1]);
        arp.extend_from_slice(&GUEST_MAC);
        arp.extend_from_slice(&GUEST.octets());
        arp.extend_from_slice(&[0; MAC_SIZE]);
        arp.extend_from_slice(&GATEWAY.octets());
        nat.handle(
            &ethernet(BROADCAST_MAC, GUEST_MAC, ETHERTYPE_ARP, &arp),
            Instant::now(),
        );
        let mut echo = vec![ICMP_ECHO_REQUEST, 0, 0, 0, 0, 1, 0, 1, 0xAB];
        let sum = checksum(&[&echo]);
        echo[2..4].copy_from_slice(&sum.to_be_bytes());
        nat.handle(
            &frame(&ipv4(GUEST, GATEWAY, PROTOCOL_ICMP, &echo)),
            Instant::now(),
        );
        let frames = nat.take_frames();
        assert_eq!(frames.len(), 2);
        assert_eq!(&frames[0][22..28], &GATEWAY_MAC);
        let reply = parse_ipv4(parse_ethernet(&frames[1]).unwrap().payload).unwrap();
        assert_eq!(reply.payload[0], ICMP_ECHO_REPLY);
        assert_eq!(checksum(&[reply.payload]), 0);
    }

    #[test]
    fn garbage_frames_are_ignored() {
        let mut nat = Nat::new(None);
        for length in 0..80 {
            let junk: Vec<u8> = (0..length).map(|index| (index * 37) as u8).collect();
            nat.handle(&junk, Instant::now());
        }
        nat.poll(Instant::now());
        assert!(nat.take_frames().is_empty());
    }
}
