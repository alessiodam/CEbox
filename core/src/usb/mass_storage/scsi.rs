use crate::usb::mass_storage::{
    BLOCK_SIZE, Disk, NO_SENSE, Phase, STATUS_GOOD, Sense, Source, status,
};

pub(super) const COMMAND_SIZE: usize = 31;
pub(super) const COMMAND_SIGNATURE: [u8; 4] = *b"USBC";
pub(super) const FLAG_DATA_IN: u8 = 0x80;
pub(super) const MAX_COMMAND_BLOCK: usize = 16;
pub(super) const COMMAND_BLOCK_START: usize = 15;
pub(super) const TEST_UNIT_READY: u8 = 0x00;
pub(super) const REQUEST_SENSE: u8 = 0x03;
pub(super) const INQUIRY: u8 = 0x12;
pub(super) const MODE_SENSE: u8 = 0x1A;
pub(super) const START_STOP: u8 = 0x1B;
pub(super) const PREVENT_REMOVAL: u8 = 0x1E;
pub(super) const READ_CAPACITY: u8 = 0x25;
pub(super) const READ: u8 = 0x28;
pub(super) const WRITE: u8 = 0x2A;
pub(super) const SYNCHRONIZE: u8 = 0x35;
pub(super) const SENSE_SIZE: usize = 18;
pub(super) const SENSE_FIXED: u8 = 0x70;
pub(super) const SENSE_EXTRA: u8 = 10;
pub(super) const BAD_OPCODE: Sense = (0x05, 0x20, 0x00);
pub(super) const OUT_OF_RANGE: Sense = (0x05, 0x21, 0x00);
pub(super) const WRITE_PROTECTED: Sense = (0x07, 0x27, 0x00);
pub(super) const MODE_WRITE_PROTECT: u8 = 0x80;
pub(super) const MODE_HEADER_LENGTH: u8 = 3;
pub(super) const INQUIRY_DATA: [u8; 36] =
    *b"\x00\x80\x04\x02\x1f\x00\x00\x00CEbox   Virtual disk    1.0 ";

impl Disk {
    pub(super) fn command(&mut self, wrapper: &[u8]) -> bool {
        let valid = wrapper.len() == COMMAND_SIZE
            && wrapper[..4] == COMMAND_SIGNATURE
            && wrapper[13] == 0
            && (1..=MAX_COMMAND_BLOCK).contains(&usize::from(wrapper[14]));
        if !valid {
            return false;
        }
        let tag = [wrapper[4], wrapper[5], wrapper[6], wrapper[7]];
        let expected =
            u32::from_le_bytes([wrapper[8], wrapper[9], wrapper[10], wrapper[11]]) as usize;
        let data_in = wrapper[12] & FLAG_DATA_IN != 0;
        let block = &wrapper[COMMAND_BLOCK_START..COMMAND_BLOCK_START + MAX_COMMAND_BLOCK];
        let reply = |bytes: Vec<u8>, status: u8| (Source::Bytes(bytes), status);
        let (source, result) = match block[0] {
            TEST_UNIT_READY | START_STOP | PREVENT_REMOVAL | SYNCHRONIZE => {
                if block[0] == SYNCHRONIZE
                    && let Ok(mut storage) = self.storage.lock()
                {
                    storage.flush();
                }
                reply(Vec::new(), STATUS_GOOD)
            }
            REQUEST_SENSE => {
                let (key, code, qualifier) = std::mem::replace(&mut self.sense, NO_SENSE);
                let mut sense = vec![0; SENSE_SIZE];
                sense[0] = SENSE_FIXED;
                sense[2] = key;
                sense[7] = SENSE_EXTRA;
                sense[12] = code;
                sense[13] = qualifier;
                sense.truncate(usize::from(block[4]));
                reply(sense, STATUS_GOOD)
            }
            INQUIRY => {
                let mut data = INQUIRY_DATA.to_vec();
                data.truncate(usize::from(u16::from_be_bytes([block[3], block[4]])));
                reply(data, STATUS_GOOD)
            }
            READ_CAPACITY => {
                let last = self.blocks().saturating_sub(1);
                let mut data = last.to_be_bytes().to_vec();
                data.extend_from_slice(&(BLOCK_SIZE as u32).to_be_bytes());
                reply(data, STATUS_GOOD)
            }
            MODE_SENSE => {
                let protect = if self.writable() {
                    0
                } else {
                    MODE_WRITE_PROTECT
                };
                let mut data = vec![MODE_HEADER_LENGTH, 0, protect, 0];
                data.truncate(usize::from(block[4]));
                reply(data, STATUS_GOOD)
            }
            READ => match self.range(block) {
                Some((lba, count)) => (Source::Blocks { lba, count }, STATUS_GOOD),
                None => {
                    let failed = self.fail(OUT_OF_RANGE);
                    (Source::Zeros(expected), failed)
                }
            },
            WRITE => {
                let range = self.range(block);
                let result = match range {
                    _ if !self.writable() => self.fail(WRITE_PROTECTED),
                    None => self.fail(OUT_OF_RANGE),
                    Some(_) => STATUS_GOOD,
                };
                self.block.clear();
                self.phase = Phase::DataOut {
                    tag,
                    expected,
                    received: 0,
                    lba: range.filter(|_| result == STATUS_GOOD).map(|(lba, _)| lba),
                    status: result,
                };
                if expected == 0 {
                    self.phase = Phase::Status(status(tag, 0, result));
                }
                return true;
            }
            _ => {
                let failed = self.fail(BAD_OPCODE);
                reply(Vec::new(), failed)
            }
        };
        self.phase = if expected == 0 {
            Phase::Status(status(tag, 0, result))
        } else if data_in {
            Phase::DataIn {
                tag,
                expected,
                sent: 0,
                source,
                status: result,
            }
        } else {
            Phase::DataOut {
                tag,
                expected,
                received: 0,
                lba: None,
                status: result,
            }
        };
        true
    }
}
