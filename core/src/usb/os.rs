use crate::{
    flashfile::OS_HEADER_SIZE,
    usb::{
        controller::Controller,
        dusb,
        error::LinkError,
        host::{Command, Host, Stage},
    },
};

pub const VIRTUAL_OS_BEGIN: u16 = 0x0002;
pub const VIRTUAL_OS_ACKNOWLEDGE: u16 = 0x0003;
pub const VIRTUAL_OS_HEADER: u16 = 0x0004;
pub const VIRTUAL_OS_DATA: u16 = 0x0005;
pub const VIRTUAL_OS_END_ACKNOWLEDGE: u16 = 0x0006;

const PING_PAYLOAD: [u8; 10] = [0x00, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0F, 0xA0];
const BEGIN_PADDING: usize = 7;
const BASE_ADDRESS: u32 = 0x3_0000;
const ADDRESS_SIZE: usize = 4;
const SIZE_FIELD: usize = 4;

pub fn ping() -> Vec<u8> {
    PING_PAYLOAD.to_vec()
}

fn begin(size: usize) -> Vec<u8> {
    let mut payload = vec![0; BEGIN_PADDING];
    payload.extend_from_slice(&u32::try_from(size).unwrap_or(u32::MAX).to_be_bytes());
    payload
}

fn packet_size(data: &[u8]) -> Option<usize> {
    let field = <[u8; SIZE_FIELD]>::try_from(data.get(..SIZE_FIELD)?).ok()?;
    let size = usize::try_from(u32::from_be_bytes(field)).ok()?;
    (size > ADDRESS_SIZE).then_some(size)
}

fn data_packet(image: &[u8], position: &mut usize, chunk: usize) -> Vec<u8> {
    let start = (*position).min(image.len());
    let end = start
        .saturating_add(chunk.saturating_sub(ADDRESS_SIZE))
        .min(image.len());
    let address = BASE_ADDRESS.wrapping_add(u32::try_from(start).unwrap_or(u32::MAX));
    let mut payload = Vec::with_capacity(ADDRESS_SIZE + end - start);
    payload.extend_from_slice(&address.to_le_bytes());
    payload.extend_from_slice(&image[start..end]);
    *position = end;
    payload
}

impl Host {
    pub(super) fn on_os_virtual(&mut self, kind: u16, data: &[u8], controller: &mut Controller) {
        let stage = self.stage;
        let Some(Command::SendOs {
            data: image,
            position,
            chunk,
        }) = &mut self.current
        else {
            return self.fail(LinkError::Malformed("command"), controller);
        };
        let (next, kind, payload) = match (stage, kind) {
            (Stage::Ping, dusb::VIRTUAL_MODE_SET) => {
                (Stage::OsBegin, VIRTUAL_OS_BEGIN, begin(image.len()))
            }
            (Stage::OsBegin, VIRTUAL_OS_ACKNOWLEDGE) => {
                let Some(size) = packet_size(data) else {
                    return self.fail(LinkError::Malformed("os acknowledge"), controller);
                };
                *chunk = size;
                let header = image.get(..OS_HEADER_SIZE).unwrap_or(image).to_vec();
                (Stage::OsHeader, VIRTUAL_OS_HEADER, header)
            }
            (Stage::OsHeader, VIRTUAL_OS_ACKNOWLEDGE) => {
                let Some(size) = packet_size(data) else {
                    return self.fail(LinkError::Malformed("os acknowledge"), controller);
                };
                *chunk = size;
                *position = 0;
                (
                    Stage::OsData,
                    VIRTUAL_OS_DATA,
                    data_packet(image, position, size),
                )
            }
            (Stage::OsData, dusb::VIRTUAL_DATA_ACKNOWLEDGE) if *position < image.len() => (
                Stage::OsData,
                VIRTUAL_OS_DATA,
                data_packet(image, position, *chunk),
            ),
            (Stage::OsData, dusb::VIRTUAL_DATA_ACKNOWLEDGE) => {
                (Stage::OsEnd, dusb::VIRTUAL_END_OF_TRANSMISSION, Vec::new())
            }
            (Stage::OsEnd, VIRTUAL_OS_END_ACKNOWLEDGE) => return self.complete_command(controller),
            _ => return self.fail(LinkError::UnexpectedPacket(kind), controller),
        };
        self.stage = next;
        self.send_virtual(kind, &payload, controller);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_packets_carry_the_flash_address_and_advance() {
        let image: Vec<u8> = (0..10).collect();
        let mut position = 0;
        let first = data_packet(&image, &mut position, 8);
        assert_eq!(first, [0x00, 0x00, 0x03, 0x00, 0, 1, 2, 3]);
        assert_eq!(position, 4);
        let second = data_packet(&image, &mut position, 8);
        assert_eq!(second, [0x04, 0x00, 0x03, 0x00, 4, 5, 6, 7]);
        let last = data_packet(&image, &mut position, 8);
        assert_eq!(last, [0x08, 0x00, 0x03, 0x00, 8, 9]);
        assert_eq!(position, image.len());
    }

    #[test]
    fn acknowledged_sizes_must_leave_room_for_data() {
        assert_eq!(packet_size(&[0, 0, 0x04, 0x00, 0, 0, 0, 0]), Some(0x400));
        assert_eq!(packet_size(&[0, 0, 0, 4]), None);
        assert_eq!(packet_size(&[0, 0]), None);
        assert_eq!(begin(0x1234)[BEGIN_PADDING..], [0, 0, 0x12, 0x34]);
    }
}
