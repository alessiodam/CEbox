use std::net::Ipv4Addr;

use crate::network::packet::{BROADCAST_MAC, ETHERTYPE_IPV4, MAC_SIZE, ethernet, udp};

pub const SERVER_PORT: u16 = 67;
pub const CLIENT_PORT: u16 = 68;
const FIXED_SIZE: usize = 236;
const MAGIC: [u8; 4] = [0x63, 0x82, 0x53, 0x63];
const OPTIONS_START: usize = FIXED_SIZE + MAGIC.len();
const BOOT_REQUEST: u8 = 1;
const BOOT_REPLY: u8 = 2;
const HARDWARE_ETHERNET: u8 = 1;
const TRANSACTION: std::ops::Range<usize> = 4..8;
const FLAGS: std::ops::Range<usize> = 10..12;
const YOUR_ADDRESS: usize = 16;
const SERVER_ADDRESS: usize = 20;
const CLIENT_HARDWARE: usize = 28;
const OPTION_PAD: u8 = 0;
const OPTION_MASK: u8 = 1;
const OPTION_ROUTER: u8 = 3;
const OPTION_DNS: u8 = 6;
const OPTION_NTP: u8 = 42;
const OPTION_LEASE: u8 = 51;
const OPTION_TYPE: u8 = 53;
const OPTION_SERVER: u8 = 54;
const OPTION_END: u8 = 255;
const DISCOVER: u8 = 1;
const OFFER: u8 = 2;
const REQUEST: u8 = 3;
const ACK: u8 = 5;
const INFORM: u8 = 8;
const LEASE_SECONDS: u32 = 86_400;

pub struct Addresses {
    pub server: Ipv4Addr,
    pub client: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub dns: Option<Ipv4Addr>,
    pub ntp: Option<Ipv4Addr>,
}

fn message_type(options: &[u8]) -> Option<u8> {
    let mut at = 0;
    while at < options.len() {
        match options[at] {
            OPTION_PAD => at += 1,
            OPTION_END => return None,
            code => {
                let length = usize::from(*options.get(at + 1)?);
                if code == OPTION_TYPE && length == 1 {
                    return options.get(at + 2).copied();
                }
                at += 2 + length;
            }
        }
    }
    None
}

pub fn client_mac(request: &[u8]) -> Option<[u8; MAC_SIZE]> {
    crate::network::packet::mac(request, CLIENT_HARDWARE)
}

fn push_option(reply: &mut Vec<u8>, code: u8, value: &[u8]) {
    reply.push(code);
    reply.push(value.len() as u8);
    reply.extend_from_slice(value);
}

pub fn reply(request: &[u8], addresses: &Addresses) -> Option<Vec<u8>> {
    if request.len() < OPTIONS_START
        || request[0] != BOOT_REQUEST
        || request[1] != HARDWARE_ETHERNET
        || request[FIXED_SIZE..OPTIONS_START] != MAGIC
    {
        return None;
    }
    let answer = match message_type(&request[OPTIONS_START..])? {
        DISCOVER => OFFER,
        REQUEST | INFORM => ACK,
        _ => return None,
    };
    let mut reply = vec![0; FIXED_SIZE];
    reply[0] = BOOT_REPLY;
    reply[1] = HARDWARE_ETHERNET;
    reply[2] = MAC_SIZE as u8;
    reply[TRANSACTION].copy_from_slice(&request[TRANSACTION]);
    reply[FLAGS].copy_from_slice(&request[FLAGS]);
    reply[YOUR_ADDRESS..YOUR_ADDRESS + 4].copy_from_slice(&addresses.client.octets());
    reply[SERVER_ADDRESS..SERVER_ADDRESS + 4].copy_from_slice(&addresses.server.octets());
    reply[CLIENT_HARDWARE..CLIENT_HARDWARE + MAC_SIZE]
        .copy_from_slice(&request[CLIENT_HARDWARE..CLIENT_HARDWARE + MAC_SIZE]);
    reply.extend_from_slice(&MAGIC);
    push_option(&mut reply, OPTION_TYPE, &[answer]);
    push_option(&mut reply, OPTION_SERVER, &addresses.server.octets());
    push_option(&mut reply, OPTION_LEASE, &LEASE_SECONDS.to_be_bytes());
    push_option(&mut reply, OPTION_MASK, &addresses.mask.octets());
    push_option(&mut reply, OPTION_ROUTER, &addresses.server.octets());
    if let Some(dns) = addresses.dns {
        push_option(&mut reply, OPTION_DNS, &dns.octets());
    }
    if let Some(ntp) = addresses.ntp {
        push_option(&mut reply, OPTION_NTP, &ntp.octets());
    }
    reply.push(OPTION_END);
    Some(reply)
}

pub fn answer(
    request: &[u8],
    addresses: &Addresses,
    server_mac: [u8; MAC_SIZE],
) -> Option<Vec<u8>> {
    let reply = reply(request, addresses)?;
    let client = client_mac(&reply).unwrap_or(BROADCAST_MAC);
    let packet = udp(
        (addresses.server, SERVER_PORT),
        (Ipv4Addr::BROADCAST, CLIENT_PORT),
        &reply,
    );
    Some(ethernet(client, server_mac, ETHERTYPE_IPV4, &packet))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: u8) -> Vec<u8> {
        let mut request = vec![0; FIXED_SIZE];
        request[0] = BOOT_REQUEST;
        request[1] = HARDWARE_ETHERNET;
        request[TRANSACTION].copy_from_slice(&[1, 2, 3, 4]);
        request[CLIENT_HARDWARE..CLIENT_HARDWARE + MAC_SIZE].copy_from_slice(&[2, 0, 0, 0, 0, 1]);
        request.extend_from_slice(&MAGIC);
        request.extend_from_slice(&[OPTION_PAD, OPTION_TYPE, 1, kind, OPTION_END]);
        request
    }

    fn addresses() -> Addresses {
        Addresses {
            server: Ipv4Addr::new(10, 0, 2, 2),
            client: Ipv4Addr::new(10, 0, 2, 15),
            mask: Ipv4Addr::new(255, 255, 255, 0),
            dns: Some(Ipv4Addr::new(10, 0, 2, 3)),
            ntp: None,
        }
    }

    #[test]
    fn discover_gets_an_offer_and_request_an_ack_for_the_guest_address() {
        let offer = reply(&request(DISCOVER), &addresses()).unwrap();
        assert_eq!(message_type(&offer[OPTIONS_START..]), Some(OFFER));
        assert_eq!(&offer[YOUR_ADDRESS..YOUR_ADDRESS + 4], &[10, 0, 2, 15]);
        assert_eq!(&offer[TRANSACTION], &[1, 2, 3, 4]);
        let ack = reply(&request(REQUEST), &addresses()).unwrap();
        assert_eq!(message_type(&ack[OPTIONS_START..]), Some(ACK));
        assert_eq!(client_mac(&ack), Some([2, 0, 0, 0, 0, 1]));
    }

    #[test]
    fn malformed_requests_get_no_answer() {
        assert!(reply(&[], &addresses()).is_none());
        let mut bad = request(DISCOVER);
        bad[FIXED_SIZE] = 0;
        assert!(reply(&bad, &addresses()).is_none());
        let mut endless = request(DISCOVER);
        endless.truncate(OPTIONS_START);
        endless.extend_from_slice(&[OPTION_TYPE, 200]);
        assert!(reply(&endless, &addresses()).is_none());
    }
}
