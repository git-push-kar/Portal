pub const DEFAULT_CHUNK_SIZE: u32 = 256 * 1024;
pub const MAX_IN_FLIGHT_CHUNKS: u16 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkBitmap {
    chunks: usize,
    bytes: Vec<u8>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BitmapError {
    #[error("chunk index out of range")]
    IndexOutOfRange,
    #[error("bitmap length mismatch")]
    LengthMismatch,
}

impl ChunkBitmap {
    pub fn new(chunks: usize) -> Self {
        Self {
            chunks,
            bytes: vec![0u8; chunks.div_ceil(8)],
        }
    }

    pub fn from_bytes(chunks: usize, bytes: &[u8]) -> Result<Self, BitmapError> {
        if bytes.len() != chunks.div_ceil(8) {
            return Err(BitmapError::LengthMismatch);
        }
        Ok(Self {
            chunks,
            bytes: bytes.to_vec(),
        })
    }

    pub fn chunks(&self) -> usize {
        self.chunks
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn set(&mut self, index: usize) -> Result<(), BitmapError> {
        if index >= self.chunks {
            return Err(BitmapError::IndexOutOfRange);
        }
        self.bytes[index / 8] |= 1 << (index % 8);
        Ok(())
    }

    pub fn contains(&self, index: usize) -> bool {
        index < self.chunks && (self.bytes[index / 8] & (1 << (index % 8))) != 0
    }

    pub fn count(&self) -> usize {
        self.bytes
            .iter()
            .map(|byte| byte.count_ones() as usize)
            .sum()
    }

    pub fn is_complete(&self) -> bool {
        self.count() == self.chunks
    }

    pub fn missing(&self) -> Vec<usize> {
        (0..self.chunks)
            .filter(|index| !self.contains(*index))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_and_reads_chunks() {
        let mut bitmap = ChunkBitmap::new(10);
        bitmap.set(0).unwrap();
        bitmap.set(9).unwrap();
        assert!(bitmap.contains(0));
        assert!(!bitmap.contains(1));
        assert!(bitmap.contains(9));
        assert_eq!(bitmap.count(), 2);
        assert_eq!(bitmap.missing(), vec![1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn rejects_out_of_range_index() {
        let mut bitmap = ChunkBitmap::new(1);
        assert_eq!(bitmap.set(1), Err(BitmapError::IndexOutOfRange));
    }

    #[test]
    fn serializes_for_resume() {
        let mut bitmap = ChunkBitmap::new(17);
        bitmap.set(3).unwrap();
        bitmap.set(16).unwrap();
        let restored = ChunkBitmap::from_bytes(17, bitmap.as_bytes()).unwrap();
        assert_eq!(restored, bitmap);
        assert!(restored.contains(3));
        assert!(restored.contains(16));
    }

    #[test]
    fn empty_bitmap_is_complete_for_zero_chunks() {
        assert!(ChunkBitmap::new(0).is_complete());
    }
}
