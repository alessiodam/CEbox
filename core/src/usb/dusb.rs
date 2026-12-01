use crate::tifile::TYPE_APPLICATION;

pub const RAW_HEADER_SIZE: usize = 5;
pub const VIRTUAL_HEADER_SIZE: usize = 6;
pub const RAW_BUFFER_REQUEST: u8 = 1;
pub const RAW_BUFFER_ALLOCATION: u8 = 2;
pub const RAW_VIRTUAL_DATA: u8 = 3;
pub const RAW_VIRTUAL_DATA_LAST: u8 = 4;
pub const RAW_ACKNOWLEDGE: u8 = 5;
pub const REQUESTED_BUFFER_SIZE: u32 = 0x400;
pub const VIRTUAL_PING: u16 = 0x0001;
pub const VIRTUAL_DIRECTORY_REQUEST: u16 = 0x0009;
pub const VIRTUAL_VARIABLE_HEADER: u16 = 0x000A;
pub const VIRTUAL_REQUEST_TO_SEND: u16 = 0x000B;
pub const VIRTUAL_VARIABLE_REQUEST: u16 = 0x000C;
pub const VIRTUAL_VARIABLE_CONTENTS: u16 = 0x000D;
pub const VIRTUAL_MODE_SET: u16 = 0x0012;
pub const VIRTUAL_DATA_ACKNOWLEDGE: u16 = 0xAA00;
pub const VIRTUAL_DELAY_ACKNOWLEDGE: u16 = 0xBB00;
pub const VIRTUAL_END_OF_TRANSMISSION: u16 = 0xDD00;
pub const VIRTUAL_ERROR: u16 = 0xEE00;

const ACKNOWLEDGE_PAYLOAD: [u8; 2] = [0xE0, 0x00];
const PING_PAYLOAD: [u8; 10] = [0x00, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x07, 0xD0];
const ATTRIBUTE_SIZE: u16 = 0x0001;
const ATTRIBUTE_TYPE: u16 = 0x0002;
const ATTRIBUTE_ARCHIVED: u16 = 0x0003;
const ATTRIBUTE_VERSION: u16 = 0x0008;
const ATTRIBUTE_TYPE_REQUEST: u16 = 0x0011;
const TYPE_PREFIX: [u8; 3] = [0xF0, 0x0F, 0x00];
const SEND_ATTRIBUTE_COUNT: u16 = 3;
const APPLICATION_ATTRIBUTE_COUNT: u16 = 2;
const TYPE_REQUEST_COUNT: u16 = 1;
const SILENT_MODE: u8 = 1;
const REQUEST_ANY_SIZE: [u8; 4] = [0xFF; 4];
const DIRECTORY_ATTRIBUTES: [u16; 3] = [ATTRIBUTE_SIZE, ATTRIBUTE_TYPE, ATTRIBUTE_ARCHIVED];
const DIRECTORY_TRAILER: [u8; 7] = [0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x01];
const REQUEST_ATTRIBUTES: [u16; 3] = [ATTRIBUTE_ARCHIVED, ATTRIBUTE_VERSION, ATTRIBUTE_SIZE];
const REQUEST_TRAILER: [u8; 2] = [0x00, 0x00];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub size: Option<u32>,
    pub type_id: Option<u8>,
    pub archived: bool,
    pub version: u8,
}

pub fn raw_packet(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(RAW_HEADER_SIZE + payload.len());
    packet.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    packet.push(kind);
    packet.extend_from_slice(payload);
    packet
}

pub fn acknowledge() -> Vec<u8> {
    raw_packet(RAW_ACKNOWLEDGE, &ACKNOWLEDGE_PAYLOAD)
}

pub fn buffer_request() -> Vec<u8> {
    raw_packet(RAW_BUFFER_REQUEST, &REQUESTED_BUFFER_SIZE.to_be_bytes())
}

pub fn virtual_packet(kind: u16, payload: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(VIRTUAL_HEADER_SIZE + payload.len());
    packet.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    packet.extend_from_slice(&kind.to_be_bytes());
    packet.extend_from_slice(payload);
    packet
}

pub fn ping() -> Vec<u8> {
    PING_PAYLOAD.to_vec()
}

fn push_name(payload: &mut Vec<u8>, name: &str) {
    payload.push(0);
    payload.push(name.len() as u8);
    payload.extend_from_slice(name.as_bytes());
    payload.push(0);
}

fn push_attribute(payload: &mut Vec<u8>, id: u16, data: &[u8]) {
    payload.extend_from_slice(&id.to_be_bytes());
    payload.extend_from_slice(&(data.len() as u16).to_be_bytes());
    payload.extend_from_slice(data);
}

fn type_data(type_id: u8) -> [u8; 4] {
    [TYPE_PREFIX[0], TYPE_PREFIX[1], TYPE_PREFIX[2], type_id]
}

pub fn request_to_send(name: &str, size: u32, type_id: u8, archived: bool, version: u8) -> Vec<u8> {
    let mut payload = Vec::new();
    push_name(&mut payload, name);
    payload.extend_from_slice(&size.to_be_bytes());
    payload.push(SILENT_MODE);
    let application = type_id == TYPE_APPLICATION;
    let count = if application {
        APPLICATION_ATTRIBUTE_COUNT
    } else {
        SEND_ATTRIBUTE_COUNT
    };
    payload.extend_from_slice(&count.to_be_bytes());
    push_attribute(&mut payload, ATTRIBUTE_TYPE, &type_data(type_id));
    push_attribute(&mut payload, ATTRIBUTE_ARCHIVED, &[u8::from(archived)]);
    if application {
        return payload;
    }
    push_attribute(
        &mut payload,
        ATTRIBUTE_VERSION,
        &u32::from(version).to_be_bytes(),
    );
    payload
}

pub fn directory_request() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&(DIRECTORY_ATTRIBUTES.len() as u32).to_be_bytes());
    for id in DIRECTORY_ATTRIBUTES {
        payload.extend_from_slice(&id.to_be_bytes());
    }
    payload.extend_from_slice(&DIRECTORY_TRAILER);
    payload
}

pub fn variable_request(name: &str, type_id: u8) -> Vec<u8> {
    let mut payload = Vec::new();
    push_name(&mut payload, name);
    payload.push(SILENT_MODE);
    payload.extend_from_slice(&REQUEST_ANY_SIZE);
    payload.extend_from_slice(&(REQUEST_ATTRIBUTES.len() as u16).to_be_bytes());
    for id in REQUEST_ATTRIBUTES {
        payload.extend_from_slice(&id.to_be_bytes());
    }
    payload.extend_from_slice(&TYPE_REQUEST_COUNT.to_be_bytes());
    push_attribute(&mut payload, ATTRIBUTE_TYPE_REQUEST, &type_data(type_id));
    payload.extend_from_slice(&REQUEST_TRAILER);
    payload
}

struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let end = self.position.checked_add(length)?;
        let slice = self.bytes.get(self.position..end)?;
        self.position = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2)
            .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let length = usize::from(self.u8()?);
        if length == 0 {
            return Some(&[]);
        }
        let text = self.take(length)?;
        self.take(1)?;
        Some(text)
    }
}

pub fn parse_header(data: &[u8]) -> Option<Header> {
    let mut cursor = Cursor {
        bytes: data,
        position: 0,
    };
    cursor.string()?;
    let name = String::from_utf8(cursor.string()?.to_vec()).ok()?;
    let mut header = Header {
        name,
        ..Header::default()
    };
    let count = cursor.u16()?;
    for _ in 0..count {
        let id = cursor.u16()?;
        if cursor.u8()? != 0 {
            continue;
        }
        let length = usize::from(cursor.u16()?);
        let value = cursor.take(length)?;
        match (id, value) {
            (ATTRIBUTE_SIZE, [a, b, c, d]) => {
                header.size = Some(u32::from_be_bytes([*a, *b, *c, *d]))
            }
            (ATTRIBUTE_TYPE, [_, _, _, type_id]) => header.type_id = Some(*type_id),
            (ATTRIBUTE_ARCHIVED, [flag, ..]) => header.archived = *flag != 0,
            (ATTRIBUTE_VERSION, [_, _, _, version]) => header.version = *version,
            _ => {}
        }
    }
    Some(header)
}

pub fn parse_error(data: &[u8]) -> u16 {
    match data {
        [high, low, ..] => u16::from_be_bytes([*high, *low]),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_to_send_matches_the_calculator_layout() {
        let payload = request_to_send("HELLO", 7, 5, false, 0);
        let packet = raw_packet(
            RAW_VIRTUAL_DATA_LAST,
            &virtual_packet(VIRTUAL_REQUEST_TO_SEND, &payload),
        );
        assert_eq!(
            packet,
            [
                0x00, 0x00, 0x00, 0x2A, 0x04, 0x00, 0x00, 0x00, 0x24, 0x00, 0x0B, 0x00, 0x05, 0x48,
                0x45, 0x4C, 0x4C, 0x4F, 0x00, 0x00, 0x00, 0x00, 0x07, 0x01, 0x00, 0x03, 0x00, 0x02,
                0x00, 0x04, 0xF0, 0x0F, 0x00, 0x05, 0x00, 0x03, 0x00, 0x01, 0x00, 0x00, 0x08, 0x00,
                0x04, 0x00, 0x00, 0x00, 0x00
            ]
        );
    }

    #[test]
    fn applications_are_sent_without_a_version_attribute() {
        let payload = request_to_send("App", 9, TYPE_APPLICATION, true, 0);
        assert_eq!(
            payload,
            [
                0x00, 0x03, b'A', b'p', b'p', 0x00, 0x00, 0x00, 0x00, 0x09, 0x01, 0x00, 0x02, 0x00,
                0x02, 0x00, 0x04, 0xF0, 0x0F, 0x00, 0x24, 0x00, 0x03, 0x00, 0x01, 0x01
            ]
        );
    }

    #[test]
    fn header_attributes_are_parsed() {
        let mut data = vec![0, 5];
        data.extend_from_slice(b"HELLO\0");
        data.extend_from_slice(&[0, 3]);
        data.extend_from_slice(&[0, 1, 0, 0, 4, 0, 0, 0, 7]);
        data.extend_from_slice(&[0, 2, 0, 0, 4, 0xF0, 0x0F, 0, 5]);
        data.extend_from_slice(&[0, 3, 0, 0, 1, 1]);
        let header = parse_header(&data).unwrap();
        assert_eq!(header.name, "HELLO");
        assert_eq!(header.size, Some(7));
        assert_eq!(header.type_id, Some(5));
        assert!(header.archived);
    }

    #[test]
    fn truncated_headers_are_rejected() {
        let data = [0, 5, b'H', b'E'];
        for length in 0..data.len() {
            assert!(parse_header(&data[..length]).is_none());
        }
        assert!(parse_header(&[0, 0, 0, 2, 0, 1, 0, 0xFF, 0xFF]).is_none());
    }
}
