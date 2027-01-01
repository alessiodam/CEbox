use std::fmt;

const MAGIC: &[u8; 8] = b"CEBOXST\x01";
const FORMAT_VERSION: u32 = 7;
const OLDEST_VERSION: u32 = 6;

#[derive(Debug, PartialEq, Eq)]
pub enum StateError {
    NotAState,
    UnsupportedVersion(u32),
    Truncated,
    Invalid(&'static str),
    TrailingData,
}

impl fmt::Display for StateError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            StateError::NotAState => write!(formatter, "the file is not a CEbox state"),
            StateError::UnsupportedVersion(version) => {
                write!(
                    formatter,
                    "the state uses format version {version}, but this CEbox reads versions {OLDEST_VERSION} to {FORMAT_VERSION}"
                )
            }
            StateError::Truncated => write!(formatter, "the state file ends too early"),
            StateError::Invalid(what) => write!(formatter, "the state has an invalid {what}"),
            StateError::TrailingData => write!(formatter, "the state has extra data after its end"),
        }
    }
}

impl std::error::Error for StateError {}

pub struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        let mut writer = Writer { bytes: Vec::new() };
        writer.bytes.extend_from_slice(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }

    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn bool(&mut self, value: bool) {
        self.bytes.push(u8::from(value));
    }

    pub fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn usize(&mut self, value: usize) {
        self.u64(value as u64);
    }

    pub fn bytes(&mut self, value: &[u8]) {
        self.u64(value.len() as u64);
        self.bytes.extend_from_slice(value);
    }

    pub fn u32s(&mut self, values: &[u32]) {
        for value in values {
            self.u32(*value);
        }
    }

    pub fn u16s(&mut self, values: &[u16]) {
        for value in values {
            self.u16(*value);
        }
    }
}

impl Default for Writer {
    fn default() -> Writer {
        Writer::new()
    }
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
    pub version: u32,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Reader<'a>, StateError> {
        if bytes.get(..MAGIC.len()) != Some(MAGIC.as_slice()) {
            return Err(StateError::NotAState);
        }
        let mut reader = Reader {
            bytes,
            position: MAGIC.len(),
            version: 0,
        };
        reader.version = reader.u32()?;
        if !(OLDEST_VERSION..=FORMAT_VERSION).contains(&reader.version) {
            return Err(StateError::UnsupportedVersion(reader.version));
        }
        Ok(reader)
    }

    pub fn finish(&self) -> Result<(), StateError> {
        if self.position == self.bytes.len() {
            Ok(())
        } else {
            Err(StateError::TrailingData)
        }
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8], StateError> {
        let end = self
            .position
            .checked_add(length)
            .ok_or(StateError::Truncated)?;
        let slice = self
            .bytes
            .get(self.position..end)
            .ok_or(StateError::Truncated)?;
        self.position = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], StateError> {
        let mut array = [0; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    pub fn u8(&mut self) -> Result<u8, StateError> {
        Ok(self.take(1)?[0])
    }

    pub fn bool(&mut self) -> Result<bool, StateError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(StateError::Invalid("flag")),
        }
    }

    pub fn u16(&mut self) -> Result<u16, StateError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32, StateError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64, StateError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub fn usize(&mut self, limit: usize, what: &'static str) -> Result<usize, StateError> {
        let value = self.u64()?;
        usize::try_from(value)
            .ok()
            .filter(|value| *value <= limit)
            .ok_or(StateError::Invalid(what))
    }

    pub fn bytes_into(&mut self, target: &mut [u8], what: &'static str) -> Result<(), StateError> {
        let length = self.u64()?;
        if length != target.len() as u64 {
            return Err(StateError::Invalid(what));
        }
        target.copy_from_slice(self.take(target.len())?);
        Ok(())
    }

    pub fn u32s(&mut self, target: &mut [u32]) -> Result<(), StateError> {
        for value in target {
            *value = self.u32()?;
        }
        Ok(())
    }

    pub fn u16s(&mut self, target: &mut [u16]) -> Result<(), StateError> {
        for value in target {
            *value = self.u16()?;
        }
        Ok(())
    }

    pub fn choice(&mut self, count: u8, what: &'static str) -> Result<u8, StateError> {
        let value = self.u8()?;
        if value < count {
            Ok(value)
        } else {
            Err(StateError::Invalid(what))
        }
    }
}

pub trait Persist {
    fn save(&self, writer: &mut Writer);
    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        let mut writer = Writer::new();
        writer.u8(7);
        writer.bool(true);
        writer.u32(0xDEAD_BEEF);
        writer.bytes(&[1, 2, 3]);
        let bytes = writer.finish();
        let mut reader = Reader::new(&bytes).unwrap();
        assert_eq!(reader.u8(), Ok(7));
        assert_eq!(reader.bool(), Ok(true));
        assert_eq!(reader.u32(), Ok(0xDEAD_BEEF));
        let mut target = [0; 3];
        reader.bytes_into(&mut target, "test").unwrap();
        assert_eq!(target, [1, 2, 3]);
        assert_eq!(reader.finish(), Ok(()));
    }

    #[test]
    fn hostile_input_is_rejected() {
        assert_eq!(Reader::new(b"nope").err(), Some(StateError::NotAState));
        let mut bytes = Writer::new().finish();
        bytes.extend_from_slice(&u64::MAX.to_le_bytes());
        let mut reader = Reader::new(&bytes).unwrap();
        let mut target = [0; 4];
        assert_eq!(
            reader.bytes_into(&mut target, "block"),
            Err(StateError::Invalid("block"))
        );
        let mut short = Writer::new().finish();
        short.push(2);
        let mut reader = Reader::new(&short).unwrap();
        assert_eq!(reader.bool(), Err(StateError::Invalid("flag")));
        assert_eq!(reader.u32(), Err(StateError::Truncated));
    }
}
