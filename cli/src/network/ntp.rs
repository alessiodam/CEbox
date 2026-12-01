use std::time::{SystemTime, UNIX_EPOCH};

pub const PORT: u16 = 123;
const PACKET_SIZE: usize = 48;
const MODE_MASK: u8 = 0x07;
const VERSION_MASK: u8 = 0x38;
const MODE_CLIENT: u8 = 3;
const MODE_SERVER: u8 = 4;
const STRATUM: u8 = 2;
const PRECISION: u8 = 0xEC;
const REFERENCE_ID: &[u8; 4] = b"CEBX";
const UNIX_TO_NTP_SECONDS: u64 = 2_208_988_800;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const FRACTION_SHIFT: u32 = 32;
const POLL: usize = 2;
const REFERENCE: usize = 12;
const REFERENCE_TIME: usize = 16;
const ORIGINATE_TIME: usize = 24;
const RECEIVE_TIME: usize = 32;
const TRANSMIT_TIME: usize = 40;
const TIMESTAMP_SIZE: usize = 8;

fn timestamp(now: SystemTime) -> [u8; TIMESTAMP_SIZE] {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = (since.as_secs() + UNIX_TO_NTP_SECONDS) as u32;
    let fraction = ((u64::from(since.subsec_nanos()) << FRACTION_SHIFT) / NANOS_PER_SECOND) as u32;
    let mut bytes = [0; TIMESTAMP_SIZE];
    bytes[..4].copy_from_slice(&seconds.to_be_bytes());
    bytes[4..].copy_from_slice(&fraction.to_be_bytes());
    bytes
}

pub fn reply(request: &[u8], now: SystemTime) -> Option<Vec<u8>> {
    let first = *request.first()?;
    if request.len() < PACKET_SIZE || first & MODE_MASK != MODE_CLIENT {
        return None;
    }
    let stamp = timestamp(now);
    let mut reply = vec![0; PACKET_SIZE];
    reply[0] = (first & VERSION_MASK) | MODE_SERVER;
    reply[1] = STRATUM;
    reply[POLL] = request[POLL];
    reply[3] = PRECISION;
    reply[REFERENCE..REFERENCE + 4].copy_from_slice(REFERENCE_ID);
    reply[REFERENCE_TIME..REFERENCE_TIME + TIMESTAMP_SIZE].copy_from_slice(&stamp);
    reply[ORIGINATE_TIME..ORIGINATE_TIME + TIMESTAMP_SIZE]
        .copy_from_slice(&request[TRANSMIT_TIME..TRANSMIT_TIME + TIMESTAMP_SIZE]);
    reply[RECEIVE_TIME..RECEIVE_TIME + TIMESTAMP_SIZE].copy_from_slice(&stamp);
    reply[TRANSMIT_TIME..TRANSMIT_TIME + TIMESTAMP_SIZE].copy_from_slice(&stamp);
    Some(reply)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn client_requests_get_the_host_time_and_their_own_timestamp_back() {
        let mut request = vec![0; PACKET_SIZE];
        request[0] = 0x23;
        request[TRANSMIT_TIME..].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reply = reply(&request, now).unwrap();
        assert_eq!(reply[0], 0x24);
        assert_eq!(
            &reply[ORIGINATE_TIME..RECEIVE_TIME],
            &[1, 2, 3, 4, 5, 6, 7, 8]
        );
        let seconds =
            u32::from_be_bytes(reply[TRANSMIT_TIME..TRANSMIT_TIME + 4].try_into().unwrap());
        assert_eq!(u64::from(seconds), 1_700_000_000 + UNIX_TO_NTP_SECONDS);
    }

    #[test]
    fn short_or_server_packets_get_no_answer() {
        assert!(reply(&[0x23; 10], SystemTime::now()).is_none());
        assert!(reply(&[0x24; PACKET_SIZE], SystemTime::now()).is_none());
        assert!(reply(&[], SystemTime::now()).is_none());
    }
}
