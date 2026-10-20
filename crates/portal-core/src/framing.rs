use std::collections::VecDeque;

pub const MAX_FRAME_LEN: usize = 1024 * 1024;
pub const LENGTH_PREFIX_LEN: usize = 4;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FrameError {
    #[error("frame exceeds maximum size")]
    TooLarge,
    #[error("incomplete frame")]
    Incomplete,
}

#[derive(Default)]
pub struct FrameDecoder {
    buffer: VecDeque<u8>,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.buffer.extend(bytes);
    }

    pub fn buffered_len(&self) -> usize {
        self.buffer.len()
    }

    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        if self.buffer.len() < LENGTH_PREFIX_LEN {
            return Ok(None);
        }
        let prefix: [u8; LENGTH_PREFIX_LEN] = self
            .buffer
            .iter()
            .take(LENGTH_PREFIX_LEN)
            .copied()
            .collect::<Vec<_>>()
            .try_into()
            .expect("length checked");
        let len = u32::from_be_bytes(prefix) as usize;
        if len > MAX_FRAME_LEN {
            return Err(FrameError::TooLarge);
        }
        if self.buffer.len() < LENGTH_PREFIX_LEN + len {
            return Ok(None);
        }
        self.buffer.drain(..LENGTH_PREFIX_LEN);
        let payload: Vec<u8> = self.buffer.drain(..len).collect();
        Ok(Some(payload))
    }
}

pub fn encode_frame(payload: &[u8], out: &mut Vec<u8>) -> Result<(), FrameError> {
    if payload.len() > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge);
    }
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_multiple_frames() {
        let mut encoded = Vec::new();
        encode_frame(b"hello", &mut encoded).unwrap();
        encode_frame(b"world", &mut encoded).unwrap();

        let mut decoder = FrameDecoder::new();
        decoder.feed(&encoded);
        assert_eq!(decoder.next_frame().unwrap(), Some(b"hello".to_vec()));
        assert_eq!(decoder.next_frame().unwrap(), Some(b"world".to_vec()));
        assert_eq!(decoder.next_frame().unwrap(), None);
    }

    #[test]
    fn handles_fragmented_input() {
        let mut encoded = Vec::new();
        encode_frame(b"fragmented", &mut encoded).unwrap();
        let mut decoder = FrameDecoder::new();
        for byte in encoded {
            decoder.feed(&[byte]);
        }
        assert_eq!(decoder.next_frame().unwrap(), Some(b"fragmented".to_vec()));
    }

    #[test]
    fn rejects_oversized_length_before_buffering_payload() {
        let mut decoder = FrameDecoder::new();
        decoder.feed(&((MAX_FRAME_LEN + 1) as u32).to_be_bytes());
        assert_eq!(decoder.next_frame(), Err(FrameError::TooLarge));
    }

    #[test]
    fn encode_rejects_oversized_payload() {
        let mut out = Vec::new();
        assert_eq!(
            encode_frame(&vec![0u8; MAX_FRAME_LEN + 1], &mut out),
            Err(FrameError::TooLarge)
        );
    }
}
