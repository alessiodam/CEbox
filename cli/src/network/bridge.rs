use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket},
};

use crate::network::{
    dhcp,
    packet::{ETHERTYPE_IPV4, MAC_SIZE, PROTOCOL_UDP, parse_ethernet, parse_ipv4, parse_udp},
};

const FRAME_LIMIT: usize = 2048;
const RECEIVE_BURST: usize = 64;
const SERVER_MAC: [u8; MAC_SIZE] = [0x52, 0x55, 0xCE, 0xB0, 0x00, 0x01];
const MAX_PREFIX: u8 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub gateway: Ipv4Addr,
    pub dns: Option<Ipv4Addr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BridgeOptions {
    pub peer: SocketAddr,
    pub lease: Option<Lease>,
}

fn address(text: &str, what: &str) -> Result<Ipv4Addr, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{what} {text} is not an IPv4 address"))
}

pub fn parse_options(
    peer: &str,
    lease: Option<&str>,
    gateway: Option<&str>,
    dns: Option<&str>,
) -> Result<BridgeOptions, String> {
    let peer = peer
        .to_socket_addrs()
        .map_err(|_| format!("bridge {peer} is not host:port"))?
        .next()
        .ok_or_else(|| format!("bridge {peer} does not resolve"))?;
    let lease = match lease {
        None => {
            if gateway.is_some() || dns.is_some() {
                return Err("gateway and dns need an address to lease".to_string());
            }
            None
        }
        Some(text) => {
            let (ip, prefix) = text
                .split_once('/')
                .ok_or_else(|| format!("address {text} is not address/prefix"))?;
            let prefix: u8 = prefix
                .parse()
                .ok()
                .filter(|prefix| (1..=MAX_PREFIX).contains(prefix))
                .ok_or_else(|| format!("prefix of {text} must be 1 to {MAX_PREFIX}"))?;
            let gateway = gateway.ok_or("a leased address needs a gateway")?;
            Some(Lease {
                address: address(ip, "address")?,
                mask: Ipv4Addr::from(u32::MAX << (32 - u32::from(prefix))),
                gateway: address(gateway, "gateway")?,
                dns: dns.map(|dns| address(dns, "dns")).transpose()?,
            })
        }
    };
    Ok(BridgeOptions { peer, lease })
}

pub struct Bridge {
    socket: Option<UdpSocket>,
    options: BridgeOptions,
    frames: Vec<Vec<u8>>,
}

impl Bridge {
    pub fn new(options: BridgeOptions) -> Bridge {
        let local = if options.peer.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let socket = UdpSocket::bind(local)
            .and_then(|socket| {
                socket.connect(options.peer)?;
                socket.set_nonblocking(true)?;
                socket.send(&[])?;
                Ok(socket)
            })
            .ok();
        Bridge {
            socket,
            options,
            frames: Vec::new(),
        }
    }

    fn lease_answer(&self, frame: &[u8]) -> Option<Vec<u8>> {
        let lease = self.options.lease?;
        let ethernet = parse_ethernet(frame)?;
        if ethernet.ethertype != ETHERTYPE_IPV4 {
            return None;
        }
        let packet = parse_ipv4(ethernet.payload)?;
        if packet.protocol != PROTOCOL_UDP {
            return None;
        }
        let datagram = parse_udp(packet.payload)?;
        if datagram.destination_port != dhcp::SERVER_PORT {
            return None;
        }
        let addresses = dhcp::Addresses {
            server: lease.gateway,
            client: lease.address,
            mask: lease.mask,
            dns: lease.dns,
            ntp: None,
        };
        Some(dhcp::answer(datagram.payload, &addresses, SERVER_MAC).unwrap_or_default())
    }

    pub fn handle(&mut self, frame: &[u8]) {
        match self.lease_answer(frame) {
            Some(answer) if answer.is_empty() => {}
            Some(answer) => self.frames.push(answer),
            None => {
                if let Some(socket) = &self.socket {
                    let _ = socket.send(frame);
                }
            }
        }
    }

    pub fn poll(&mut self) {
        let Some(socket) = &self.socket else {
            return;
        };
        let mut buffer = [0; FRAME_LIMIT];
        for _ in 0..RECEIVE_BURST {
            match socket.recv(&mut buffer) {
                Ok(0) => {}
                Ok(count) => self.frames.push(buffer[..count].to_vec()),
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
    }

    pub fn take_frames(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.frames)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::network::packet::{ethernet, udp};

    const GUEST_MAC: [u8; MAC_SIZE] = [0x02, 0, 0, 0, 0, 0x15];
    const WAIT: Duration = Duration::from_secs(5);

    fn peer() -> UdpSocket {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(WAIT)).unwrap();
        socket
    }

    fn options(peer: &UdpSocket, lease: Option<&str>) -> BridgeOptions {
        let address = peer.local_addr().unwrap().to_string();
        parse_options(&address, lease, lease.map(|_| "192.168.84.1"), None).unwrap()
    }

    fn receive_frames(bridge: &mut Bridge) -> Vec<Vec<u8>> {
        let deadline = Instant::now() + WAIT;
        loop {
            bridge.poll();
            let frames = bridge.take_frames();
            if !frames.is_empty() || Instant::now() > deadline {
                return frames;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn discover() -> Vec<u8> {
        let mut request = vec![0; 236];
        request[0] = 1;
        request[1] = 1;
        request[28..34].copy_from_slice(&GUEST_MAC);
        request.extend_from_slice(&[0x63, 0x82, 0x53, 0x63, 53, 1, 1, 255]);
        let packet = udp(
            (Ipv4Addr::UNSPECIFIED, dhcp::CLIENT_PORT),
            (Ipv4Addr::BROADCAST, dhcp::SERVER_PORT),
            &request,
        );
        ethernet([0xFF; MAC_SIZE], GUEST_MAC, ETHERTYPE_IPV4, &packet)
    }

    #[test]
    fn frames_travel_both_ways_and_the_peer_learns_the_bridge_from_a_hello() {
        let peer = peer();
        let mut bridge = Bridge::new(options(&peer, None));
        let mut buffer = [0; FRAME_LIMIT];
        let (count, bridge_address) = peer.recv_from(&mut buffer).unwrap();
        assert_eq!(count, 0);
        bridge.handle(b"from the calculator");
        let (count, _) = peer.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..count], b"from the calculator");
        peer.send_to(b"to the calculator", bridge_address).unwrap();
        assert_eq!(receive_frames(&mut bridge), [b"to the calculator".to_vec()]);
    }

    #[test]
    fn a_lease_answers_dhcp_locally_and_forwards_everything_else() {
        let peer = peer();
        let mut bridge = Bridge::new(options(&peer, Some("192.168.84.2/24")));
        let mut buffer = [0; FRAME_LIMIT];
        peer.recv_from(&mut buffer).unwrap();
        bridge.handle(&discover());
        let offers = bridge.take_frames();
        assert_eq!(offers.len(), 1);
        let offer = parse_ethernet(&offers[0]).unwrap();
        assert_eq!(offer.destination, GUEST_MAC);
        let packet = parse_ipv4(offer.payload).unwrap();
        assert_eq!(packet.source, Ipv4Addr::new(192, 168, 84, 1));
        let reply = parse_udp(packet.payload).unwrap().payload;
        assert_eq!(&reply[16..20], &[192, 168, 84, 2]);
        bridge.handle(b"not dhcp");
        let (count, _) = peer.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..count], b"not dhcp");
    }

    #[test]
    fn bad_options_are_refused() {
        assert!(parse_options("nowhere", None, None, None).is_err());
        assert!(parse_options("127.0.0.1:9", Some("192.168.84.2"), Some("1.1.1.1"), None).is_err());
        assert!(
            parse_options(
                "127.0.0.1:9",
                Some("192.168.84.2/31"),
                Some("1.1.1.1"),
                None
            )
            .is_err()
        );
        assert!(parse_options("127.0.0.1:9", Some("192.168.84.2/24"), None, None).is_err());
        assert!(parse_options("127.0.0.1:9", None, Some("1.1.1.1"), None).is_err());
        let lease = parse_options(
            "127.0.0.1:9",
            Some("10.1.2.3/16"),
            Some("10.1.0.1"),
            Some("1.1.1.1"),
        )
        .unwrap()
        .lease
        .unwrap();
        assert_eq!(lease.mask, Ipv4Addr::new(255, 255, 0, 0));
        assert_eq!(lease.dns, Some(Ipv4Addr::new(1, 1, 1, 1)));
    }
}
