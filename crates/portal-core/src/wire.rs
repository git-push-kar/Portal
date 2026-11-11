//! Application messages carried inside authenticated envelopes.
//!
//! Every message is CBOR and is validated against explicit bounds after
//! decoding and before use. The envelope already caps the encoded size at
//! [`MAX_ENVELOPE_PAYLOAD`], so no single message can force a large
//! allocation; the per-field limits below keep semantics bounded as well.

use serde::{Deserialize, Serialize};

use crate::envelope::MAX_ENVELOPE_PAYLOAD;
use crate::pairing::LanHint;

pub const WIRE_VERSION: u8 = 1;
/// Plaintext bytes per chunk; leaves room for CBOR overhead in an envelope.
pub const CHUNK_DATA_LEN: usize = 48 * 1024;
pub const MAX_TEXT_LEN: usize = 48 * 1024;
pub const MAX_NAME_LEN: usize = 255;
pub const MAX_OFFER_ITEMS: usize = 1000;
pub const MAX_ITEM_SIZE: u64 = 64 * 1024 * 1024 * 1024;
pub const MAX_REASON_LEN: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentKind {
    File,
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferItem {
    /// Relative path as sent; sanitized by the receiver before any use.
    pub name: String,
    pub size: u64,
    pub mime: Option<String>,
    #[serde(with = "serde_bytes")]
    pub blake3: [u8; 32],
    pub kind: ContentKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    /// First message on every session, both directions.
    Hello {
        v: u8,
        name: String,
        lan: Vec<LanHint>,
    },
    /// Sent by both sides after the user accepted the SAS during pairing.
    PairingConfirmed {
        name: String,
    },
    PairingRejected,
    Text {
        id: u64,
        text: String,
    },
    Url {
        id: u64,
        url: String,
    },
    Offer {
        id: u64,
        items: Vec<OfferItem>,
    },
    Accept {
        id: u64,
    },
    Reject {
        id: u64,
        reason: String,
    },
    Chunk {
        id: u64,
        item: u32,
        offset: u64,
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
    /// Receiver's verdict on a whole transfer, after hashing every item.
    Complete {
        id: u64,
        ok: bool,
        reason: String,
    },
    Ack {
        id: u64,
    },
    Cancel {
        id: u64,
    },
    Ping,
    Pong,
    Close,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WireError {
    #[error("message encoding failed")]
    Encode,
    #[error("message is malformed")]
    Malformed,
    #[error("message exceeds protocol limits: {0}")]
    Limit(&'static str),
}

impl Message {
    pub fn encode(&self) -> Result<Vec<u8>, WireError> {
        self.validate()?;
        let mut out = Vec::new();
        ciborium::into_writer(self, &mut out).map_err(|_| WireError::Encode)?;
        if out.len() > MAX_ENVELOPE_PAYLOAD {
            return Err(WireError::Limit("encoded size"));
        }
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        if bytes.len() > MAX_ENVELOPE_PAYLOAD {
            return Err(WireError::Limit("encoded size"));
        }
        let message: Self = ciborium::from_reader(bytes).map_err(|_| WireError::Malformed)?;
        message.validate()?;
        Ok(message)
    }

    pub fn validate(&self) -> Result<(), WireError> {
        match self {
            Self::Hello { name, lan, .. } => {
                bound(name.len() <= MAX_NAME_LEN, "hello name")?;
                bound(lan.len() <= 8, "hello hints")?;
                for hint in lan {
                    bound(hint.ip.len() <= 64, "hint ip")?;
                }
            }
            Self::PairingConfirmed { name } => bound(name.len() <= MAX_NAME_LEN, "name")?,
            Self::Text { text, .. } => bound(text.len() <= MAX_TEXT_LEN, "text")?,
            Self::Url { url, .. } => {
                bound(url.len() <= 8 * 1024, "url")?;
                bound(
                    url.starts_with("https://") || url.starts_with("http://"),
                    "url scheme",
                )?;
            }
            Self::Offer { items, .. } => {
                bound(!items.is_empty(), "empty offer")?;
                bound(items.len() <= MAX_OFFER_ITEMS, "offer items")?;
                for item in items {
                    bound(!item.name.is_empty(), "item name")?;
                    bound(item.name.len() <= 4 * MAX_NAME_LEN, "item name")?;
                    bound(item.size <= MAX_ITEM_SIZE, "item size")?;
                    if let Some(mime) = &item.mime {
                        bound(mime.len() <= 127, "mime")?;
                    }
                }
            }
            Self::Reject { reason, .. } | Self::Complete { reason, .. } => {
                bound(reason.len() <= MAX_REASON_LEN, "reason")?
            }
            Self::Chunk { data, .. } => {
                bound(!data.is_empty(), "empty chunk")?;
                bound(data.len() <= CHUNK_DATA_LEN, "chunk size")?;
            }
            Self::PairingRejected
            | Self::Accept { .. }
            | Self::Ack { .. }
            | Self::Cancel { .. }
            | Self::Ping
            | Self::Pong
            | Self::Close => {}
        }
        Ok(())
    }
}

fn bound(ok: bool, what: &'static str) -> Result<(), WireError> {
    if ok {
        Ok(())
    } else {
        Err(WireError::Limit(what))
    }
}

/// Truncates a string to at most `max` bytes on a character boundary.
pub fn truncate_utf8(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_size_chunk_fits_in_an_envelope() {
        let message = Message::Chunk {
            id: u64::MAX,
            item: u32::MAX,
            offset: u64::MAX,
            data: vec![0xFF; CHUNK_DATA_LEN],
        };
        let encoded = message.encode().unwrap();
        assert!(encoded.len() <= MAX_ENVELOPE_PAYLOAD);
        assert_eq!(Message::decode(&encoded).unwrap(), message);
    }

    #[test]
    fn rejects_out_of_bounds_messages() {
        assert!(Message::Text {
            id: 1,
            text: "x".repeat(MAX_TEXT_LEN + 1)
        }
        .encode()
        .is_err());
        assert!(Message::Url {
            id: 1,
            url: "javascript:alert(1)".into()
        }
        .encode()
        .is_err());
        assert!(Message::Offer {
            id: 1,
            items: vec![]
        }
        .encode()
        .is_err());
        assert_eq!(
            Message::decode(b"\xff\x00garbage"),
            Err(WireError::Malformed)
        );
    }

    #[test]
    fn truncation_respects_char_boundaries() {
        assert_eq!(truncate_utf8("héllo", 2), "h");
        assert_eq!(truncate_utf8("abc", 10), "abc");
    }
}
