#![no_main]

use std::{
    net::Ipv4Addr,
    time::{Duration, SystemTime},
};

use cebox::network::{
    DNS, GATEWAY, GATEWAY_MAC, GUEST, dhcp, ntp, offload,
    packet::{
        ETHERTYPE_ARP, ETHERTYPE_IPV4, PROTOCOL_TCP, PROTOCOL_UDP, arp_reply, parse_arp_request,
        parse_ethernet, parse_ipv4, parse_tcp, parse_udp, transport_checksum_ok,
    },
};
use libfuzzer_sys::fuzz_target;

const CLOCK_SECONDS: u64 = 1_700_000_000;
const NETMASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);

fn transport(protocol: u8, payload: &[u8], addresses: &dhcp::Addresses) {
    match protocol {
        PROTOCOL_UDP => {
            if let Some(datagram) = parse_udp(payload) {
                let _ = dhcp::client_mac(datagram.payload);
                let _ = dhcp::reply(datagram.payload, addresses);
                let clock = SystemTime::UNIX_EPOCH + Duration::from_secs(CLOCK_SECONDS);
                let _ = ntp::reply(datagram.payload, clock);
            }
        }
        PROTOCOL_TCP => {
            let _ = parse_tcp(payload);
        }
        _ => {}
    }
}

fuzz_target!(|data: &[u8]| {
    let addresses = dhcp::Addresses {
        server: GATEWAY,
        client: GUEST,
        mask: NETMASK,
        dns: Some(DNS),
        ntp: Some(GATEWAY),
    };
    let _ = offload::reply(data);
    let _ = dhcp::reply(data, &addresses);
    let _ = ntp::reply(data, SystemTime::UNIX_EPOCH);
    transport(
        data.first().copied().unwrap_or(0),
        data.get(1..).unwrap_or(&[]),
        &addresses,
    );
    if let Some(packet) = parse_ipv4(data) {
        let _ = transport_checksum_ok(&packet);
        transport(packet.protocol, packet.payload, &addresses);
    }
    let Some(frame) = parse_ethernet(data) else {
        return;
    };
    match frame.ethertype {
        ETHERTYPE_ARP => {
            if let Some(request) = parse_arp_request(frame.payload) {
                let reply = arp_reply(&request, GATEWAY_MAC);
                assert!(parse_ethernet(&reply).is_some());
            }
        }
        ETHERTYPE_IPV4 => {
            if let Some(packet) = parse_ipv4(frame.payload) {
                let _ = transport_checksum_ok(&packet);
                let _ = packet.source == Ipv4Addr::UNSPECIFIED;
                transport(packet.protocol, packet.payload, &addresses);
            }
        }
        _ => {}
    }
});
