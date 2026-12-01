pub const MIN_FRAME: usize = 14;
pub const MAX_FRAME: usize = 1514;
const PREFIX: usize = 2;
const MAX_PACKET: usize = 64;
const STREAM_LIMIT: usize = 4 * (PREFIX + MAX_FRAME);

pub fn encode(frame: &[u8]) -> Option<Vec<u8>> {
    if !(MIN_FRAME..=MAX_FRAME).contains(&frame.len()) {
        return None;
    }
    let mut transfer = Vec::with_capacity(PREFIX + frame.len() + 1);
    transfer.extend_from_slice(&(frame.len() as u16).to_be_bytes());
    transfer.extend_from_slice(frame);
    if transfer.len().is_multiple_of(MAX_PACKET) {
        transfer.push(0);
    }
    Some(transfer)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decoder {
    stream: Vec<u8>,
}

impl Decoder {
    pub fn push(&mut self, bytes: &[u8], frames: &mut Vec<Vec<u8>>) {
        if self.stream.len() + bytes.len() > STREAM_LIMIT {
            self.stream.clear();
        }
        self.stream.extend_from_slice(bytes);
        let mut start = 0;
        while self.stream.len() - start >= PREFIX {
            let length = usize::from(u16::from_be_bytes([
                self.stream[start],
                self.stream[start + 1],
            ]));
            if !(MIN_FRAME..=MAX_FRAME).contains(&length) {
                start += 1;
                continue;
            }
            let end = start + PREFIX + length;
            if end > self.stream.len() {
                break;
            }
            frames.push(self.stream[start + PREFIX..end].to_vec());
            start = end;
        }
        self.stream.drain(..start);
    }

    pub fn clear(&mut self) {
        self.stream.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfers_that_end_on_a_packet_boundary_get_one_pad_byte() {
        assert_eq!(encode(&[7; 62]).unwrap().len(), 65);
        assert_eq!(encode(&[7; 61]).unwrap().len(), 63);
        assert!(encode(&[0; 13]).is_none());
        assert!(encode(&[0; 1515]).is_none());
    }

    #[test]
    fn the_decoder_reassembles_split_frames_and_resyncs_after_garbage() {
        let mut decoder = Decoder::default();
        let mut frames = Vec::new();
        let first = encode(&[1; 20]).unwrap();
        let second = encode(&[2; 30]).unwrap();
        decoder.push(&[0xFF, 0xFF], &mut frames);
        decoder.push(&first[..5], &mut frames);
        assert!(frames.is_empty());
        decoder.push(&first[5..], &mut frames);
        decoder.push(&second, &mut frames);
        assert_eq!(frames, vec![vec![1; 20], vec![2; 30]]);
    }

    #[test]
    fn endless_partial_frames_never_grow_the_buffer_past_its_limit() {
        let mut decoder = Decoder::default();
        let mut frames = Vec::new();
        for _ in 0..10_000 {
            decoder.push(&[0x05, 0xEA, 0], &mut frames);
        }
        assert!(decoder.stream.len() <= STREAM_LIMIT);
    }
}
