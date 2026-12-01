use std::net::Ipv4Addr;

pub const ETHERNET_HEADER: usize = 14;
pub const ETHERTYPE_IPV4: u16 = 0x0800;
pub const ETHERTYPE_ARP: u16 = 0x0806;
pub const PROTOCOL_ICMP: u8 = 1;
pub const PROTOCOL_TCP: u8 = 6;
pub const PROTOCOL_UDP: u8 = 17;
pub const IPV4_HEADER: usize = 20;
pub const UDP_HEADER: usize = 8;
pub const TCP_HEADER: usize = 20;
pub const MAC_SIZE: usize = 6;
pub const BROADCAST_MAC: [u8; MAC_SIZE] = [0xFF; MAC_SIZE];
const ARP_SIZE: usize = 28;
const ARP_REQUEST: u16 = 1;
const ARP_REPLY: u16 = 2;
const ARP_HARDWARE_ETHERNET: u16 = 1;
const IPV4_VERSION_AND_LENGTH: u8 = 0x45;
const IPV4_VERSION: u8 = 4;
const IPV4_DONT_FRAGMENT: u16 = 0x4000;
const IPV4_FRAGMENT_MASK: u16 = 0x3FFF;
const DEFAULT_TTL: u8 = 64;
const TCP_DATA_OFFSET_SHIFT: u8 = 4;
const TCP_OPTION_END: u8 = 0;
const TCP_OPTION_NOP: u8 = 1;
const TCP_OPTION_MSS: u8 = 2;
const TCP_OPTION_MSS_LENGTH: u8 = 4;
const WORD: usize = 4;

pub fn checksum(chunks: &[&[u8]]) -> u16 {
    let mut sum: u32 = 0;
    let mut odd: Option<u8> = None;
    for chunk in chunks {
        for &byte in *chunk {
            match odd.take() {
                Some(high) => sum += u32::from(u16::from_be_bytes([high, byte])),
                None => odd = Some(byte),
            }
        }
    }
    if let Some(high) = odd {
        sum += u32::from(u16::from_be_bytes([high, 0]));
    }
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(at..at + WORD)?.try_into().ok()?,
    ))
}

fn address(bytes: &[u8], at: usize) -> Option<Ipv4Addr> {
    let octets: [u8; 4] = bytes.get(at..at + WORD)?.try_into().ok()?;
    Some(Ipv4Addr::from(octets))
}

pub fn mac(bytes: &[u8], at: usize) -> Option<[u8; MAC_SIZE]> {
    bytes.get(at..at + MAC_SIZE)?.try_into().ok()
}

pub struct Ethernet<'a> {
    pub destination: [u8; MAC_SIZE],
    pub source: [u8; MAC_SIZE],
    pub ethertype: u16,
    pub payload: &'a [u8],
}

pub fn parse_ethernet(frame: &[u8]) -> Option<Ethernet<'_>> {
    Some(Ethernet {
        destination: mac(frame, 0)?,
        source: mac(frame, MAC_SIZE)?,
        ethertype: be16(frame, 2 * MAC_SIZE)?,
        payload: frame.get(ETHERNET_HEADER..)?,
    })
}

pub fn ethernet(
    destination: [u8; MAC_SIZE],
    source: [u8; MAC_SIZE],
    ethertype: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut frame = Vec::with_capacity(ETHERNET_HEADER + payload.len());
    frame.extend_from_slice(&destination);
    frame.extend_from_slice(&source);
    frame.extend_from_slice(&ethertype.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

pub struct ArpRequest {
    pub sender_mac: [u8; MAC_SIZE],
    pub sender_ip: Ipv4Addr,
    pub target_ip: Ipv4Addr,
}

pub fn parse_arp_request(payload: &[u8]) -> Option<ArpRequest> {
    if payload.len() < ARP_SIZE
        || be16(payload, 0)? != ARP_HARDWARE_ETHERNET
        || be16(payload, 2)? != ETHERTYPE_IPV4
        || be16(payload, 6)? != ARP_REQUEST
    {
        return None;
    }
    Some(ArpRequest {
        sender_mac: mac(payload, 8)?,
        sender_ip: address(payload, 14)?,
        target_ip: address(payload, 24)?,
    })
}

pub fn arp_reply(request: &ArpRequest, our_mac: [u8; MAC_SIZE]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(ARP_SIZE);
    payload.extend_from_slice(&ARP_HARDWARE_ETHERNET.to_be_bytes());
    payload.extend_from_slice(&ETHERTYPE_IPV4.to_be_bytes());
    payload.extend_from_slice(&[MAC_SIZE as u8, WORD as u8]);
    payload.extend_from_slice(&ARP_REPLY.to_be_bytes());
    payload.extend_from_slice(&our_mac);
    payload.extend_from_slice(&request.target_ip.octets());
    payload.extend_from_slice(&request.sender_mac);
    payload.extend_from_slice(&request.sender_ip.octets());
    ethernet(request.sender_mac, our_mac, ETHERTYPE_ARP, &payload)
}

pub struct Ipv4<'a> {
    pub source: Ipv4Addr,
    pub destination: Ipv4Addr,
    pub protocol: u8,
    pub payload: &'a [u8],
}

pub fn parse_ipv4(packet: &[u8]) -> Option<Ipv4<'_>> {
    let first = *packet.first()?;
    let header = usize::from(first & 0x0F) * WORD;
    let total = usize::from(be16(packet, 2)?);
    let fragment = be16(packet, 6)?;
    if first >> 4 != IPV4_VERSION
        || header < IPV4_HEADER
        || total < header
        || total > packet.len()
        || fragment & IPV4_FRAGMENT_MASK != 0
        || checksum(&[packet.get(..header)?]) != 0
    {
        return None;
    }
    Some(Ipv4 {
        protocol: *packet.get(9)?,
        source: address(packet, 12)?,
        destination: address(packet, 16)?,
        payload: packet.get(header..total)?,
    })
}

pub fn ipv4(source: Ipv4Addr, destination: Ipv4Addr, protocol: u8, payload: &[u8]) -> Vec<u8> {
    let total = (IPV4_HEADER + payload.len()) as u16;
    let mut packet = Vec::with_capacity(usize::from(total));
    packet.push(IPV4_VERSION_AND_LENGTH);
    packet.push(0);
    packet.extend_from_slice(&total.to_be_bytes());
    packet.extend_from_slice(&[0, 0]);
    packet.extend_from_slice(&IPV4_DONT_FRAGMENT.to_be_bytes());
    packet.push(DEFAULT_TTL);
    packet.push(protocol);
    packet.extend_from_slice(&[0, 0]);
    packet.extend_from_slice(&source.octets());
    packet.extend_from_slice(&destination.octets());
    let sum = checksum(&[&packet]);
    packet[10..12].copy_from_slice(&sum.to_be_bytes());
    packet.extend_from_slice(payload);
    packet
}

fn pseudo_header(source: Ipv4Addr, destination: Ipv4Addr, protocol: u8, length: usize) -> [u8; 12] {
    let mut header = [0; 12];
    header[..4].copy_from_slice(&source.octets());
    header[4..8].copy_from_slice(&destination.octets());
    header[9] = protocol;
    header[10..].copy_from_slice(&(length as u16).to_be_bytes());
    header
}

pub struct Udp<'a> {
    pub source_port: u16,
    pub destination_port: u16,
    pub payload: &'a [u8],
}

pub fn parse_udp(segment: &[u8]) -> Option<Udp<'_>> {
    let length = usize::from(be16(segment, 4)?);
    if length < UDP_HEADER || length > segment.len() {
        return None;
    }
    Some(Udp {
        source_port: be16(segment, 0)?,
        destination_port: be16(segment, 2)?,
        payload: segment.get(UDP_HEADER..length)?,
    })
}

pub fn udp(source: (Ipv4Addr, u16), destination: (Ipv4Addr, u16), payload: &[u8]) -> Vec<u8> {
    let length = UDP_HEADER + payload.len();
    let mut segment = Vec::with_capacity(length);
    segment.extend_from_slice(&source.1.to_be_bytes());
    segment.extend_from_slice(&destination.1.to_be_bytes());
    segment.extend_from_slice(&(length as u16).to_be_bytes());
    segment.extend_from_slice(&[0, 0]);
    segment.extend_from_slice(payload);
    let pseudo = pseudo_header(source.0, destination.0, PROTOCOL_UDP, length);
    let sum = match checksum(&[&pseudo, &segment]) {
        0 => 0xFFFF,
        sum => sum,
    };
    segment[6..8].copy_from_slice(&sum.to_be_bytes());
    ipv4(source.0, destination.0, PROTOCOL_UDP, &segment)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Flags {
    pub fin: bool,
    pub syn: bool,
    pub rst: bool,
    pub psh: bool,
    pub ack: bool,
}

impl Flags {
    const FIN: u8 = 0x01;
    const SYN: u8 = 0x02;
    const RST: u8 = 0x04;
    const PSH: u8 = 0x08;
    const ACK: u8 = 0x10;

    fn from_byte(byte: u8) -> Flags {
        Flags {
            fin: byte & Flags::FIN != 0,
            syn: byte & Flags::SYN != 0,
            rst: byte & Flags::RST != 0,
            psh: byte & Flags::PSH != 0,
            ack: byte & Flags::ACK != 0,
        }
    }

    fn to_byte(self) -> u8 {
        [
            (self.fin, Flags::FIN),
            (self.syn, Flags::SYN),
            (self.rst, Flags::RST),
            (self.psh, Flags::PSH),
            (self.ack, Flags::ACK),
        ]
        .into_iter()
        .filter(|(set, _)| *set)
        .fold(0, |byte, (_, bit)| byte | bit)
    }
}

pub struct Tcp<'a> {
    pub source_port: u16,
    pub destination_port: u16,
    pub sequence: u32,
    pub acknowledgment: u32,
    pub flags: Flags,
    pub window: u16,
    pub mss: Option<u16>,
    pub payload: &'a [u8],
}

fn mss_option(options: &[u8]) -> Option<u16> {
    let mut at = 0;
    while at < options.len() {
        match options[at] {
            TCP_OPTION_END => return None,
            TCP_OPTION_NOP => at += 1,
            kind => {
                let length = usize::from(*options.get(at + 1)?);
                if length < 2 {
                    return None;
                }
                if kind == TCP_OPTION_MSS && length == usize::from(TCP_OPTION_MSS_LENGTH) {
                    return be16(options, at + 2);
                }
                at += length;
            }
        }
    }
    None
}

pub fn parse_tcp(segment: &[u8]) -> Option<Tcp<'_>> {
    let header = usize::from(*segment.get(12)? >> TCP_DATA_OFFSET_SHIFT) * WORD;
    if header < TCP_HEADER || header > segment.len() {
        return None;
    }
    Some(Tcp {
        source_port: be16(segment, 0)?,
        destination_port: be16(segment, 2)?,
        sequence: be32(segment, 4)?,
        acknowledgment: be32(segment, 8)?,
        flags: Flags::from_byte(*segment.get(13)?),
        window: be16(segment, 14)?,
        mss: mss_option(segment.get(TCP_HEADER..header)?),
        payload: segment.get(header..)?,
    })
}

pub struct TcpOut<'a> {
    pub source: (Ipv4Addr, u16),
    pub destination: (Ipv4Addr, u16),
    pub sequence: u32,
    pub acknowledgment: u32,
    pub flags: Flags,
    pub window: u16,
    pub mss: Option<u16>,
    pub payload: &'a [u8],
}

pub fn tcp(segment: &TcpOut) -> Vec<u8> {
    let options = segment.mss.map_or(0, |_| WORD);
    let header = TCP_HEADER + options;
    let mut bytes = Vec::with_capacity(header + segment.payload.len());
    bytes.extend_from_slice(&segment.source.1.to_be_bytes());
    bytes.extend_from_slice(&segment.destination.1.to_be_bytes());
    bytes.extend_from_slice(&segment.sequence.to_be_bytes());
    bytes.extend_from_slice(&segment.acknowledgment.to_be_bytes());
    bytes.push(((header / WORD) as u8) << TCP_DATA_OFFSET_SHIFT);
    bytes.push(segment.flags.to_byte());
    bytes.extend_from_slice(&segment.window.to_be_bytes());
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    if let Some(mss) = segment.mss {
        bytes.extend_from_slice(&[TCP_OPTION_MSS, TCP_OPTION_MSS_LENGTH]);
        bytes.extend_from_slice(&mss.to_be_bytes());
    }
    bytes.extend_from_slice(segment.payload);
    let pseudo = pseudo_header(
        segment.source.0,
        segment.destination.0,
        PROTOCOL_TCP,
        bytes.len(),
    );
    let sum = checksum(&[&pseudo, &bytes]);
    bytes[16..18].copy_from_slice(&sum.to_be_bytes());
    ipv4(
        segment.source.0,
        segment.destination.0,
        PROTOCOL_TCP,
        &bytes,
    )
}

pub fn transport_checksum_ok(packet: &Ipv4) -> bool {
    let unchecked_udp = packet.protocol == PROTOCOL_UDP && be16(packet.payload, 6) == Some(0);
    if unchecked_udp || (packet.protocol != PROTOCOL_UDP && packet.protocol != PROTOCOL_TCP) {
        return true;
    }
    let pseudo = pseudo_header(
        packet.source,
        packet.destination,
        packet.protocol,
        packet.payload.len(),
    );
    checksum(&[&pseudo, packet.payload]) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
    const B: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);

    #[test]
    fn built_ipv4_headers_verify_and_parse_back() {
        let packet = ipv4(A, B, PROTOCOL_UDP, &[1, 2, 3]);
        let parsed = parse_ipv4(&packet).unwrap();
        assert_eq!((parsed.source, parsed.destination), (A, B));
        assert_eq!(parsed.payload, &[1, 2, 3]);
    }

    #[test]
    fn tcp_segments_round_trip_with_their_options_and_checksum() {
        let packet = tcp(&TcpOut {
            source: (A, 4000),
            destination: (B, 80),
            sequence: 7,
            acknowledgment: 9,
            flags: Flags {
                syn: true,
                ack: true,
                ..Flags::default()
            },
            window: 1024,
            mss: Some(1460),
            payload: b"hi",
        });
        let ip = parse_ipv4(&packet).unwrap();
        assert!(transport_checksum_ok(&ip));
        let segment = parse_tcp(ip.payload).unwrap();
        assert_eq!(segment.mss, Some(1460));
        assert_eq!(segment.payload, b"hi");
        assert!(segment.flags.syn && segment.flags.ack && !segment.flags.fin);
        assert_eq!((segment.sequence, segment.acknowledgment), (7, 9));
    }

    #[test]
    fn udp_checksums_verify() {
        let packet = udp((A, 68), (B, 67), b"payload");
        let ip = parse_ipv4(&packet).unwrap();
        assert!(transport_checksum_ok(&ip));
        assert_eq!(parse_udp(ip.payload).unwrap().payload, b"payload");
    }

    #[test]
    fn truncated_and_hostile_packets_are_rejected() {
        let packet = ipv4(A, B, PROTOCOL_TCP, &[0; 40]);
        for cut in 0..packet.len() - 1 {
            let _ = parse_ipv4(&packet[..cut]).map(|ip| parse_tcp(ip.payload));
        }
        let mut lying = packet.clone();
        lying[2] = 0xFF;
        assert!(parse_ipv4(&lying).is_none());
        assert!(parse_tcp(&[0; 12]).is_none());
        assert!(mss_option(&[TCP_OPTION_MSS, 0]).is_none());
        assert!(parse_ethernet(&[0; 5]).is_none());
        assert!(parse_arp_request(&[0; 27]).is_none());
    }
}
