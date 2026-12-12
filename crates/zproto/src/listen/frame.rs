//! Khung nhị phân của WebSocket Zalo (`docs/protocol-notes.md` mục 5.2):
//! `[version u8][cmd u16 LE][subCmd u8][payload JSON UTF-8]`.

use serde_json::Value;

use crate::{Error, Result};

/// Độ dài header.
pub const HEADER_LEN: usize = 4;

/// Một frame WebSocket đã tách header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub version: u8,
    pub cmd: u16,
    pub sub_cmd: u8,
    /// JSON UTF-8 (có thể rỗng).
    pub payload: Vec<u8>,
}

impl Frame {
    /// Frame gửi đi với payload là JSON của `data`.
    pub fn new(version: u8, cmd: u16, sub_cmd: u8, data: &Value) -> Self {
        Self {
            version,
            cmd,
            sub_cmd,
            payload: data.to_string().into_bytes(),
        }
    }

    /// `[version, cmd & 0xFF, cmd >> 8, subCmd] + payload`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + self.payload.len());
        out.push(self.version);
        out.extend_from_slice(&self.cmd.to_le_bytes());
        out.push(self.sub_cmd);
        out.extend_from_slice(&self.payload);
        out
    }

    /// Tách header; lỗi nếu ngắn hơn 4 byte.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER_LEN {
            return Err(Error::Decode(format!(
                "frame WS quá ngắn ({} byte)",
                bytes.len()
            )));
        }
        Ok(Self {
            version: bytes[0],
            cmd: u16::from_le_bytes([bytes[1], bytes[2]]),
            sub_cmd: bytes[3],
            payload: bytes[HEADER_LEN..].to_vec(),
        })
    }

    /// Payload dạng JSON; `None` nếu rỗng (zca-js bỏ qua frame rỗng).
    pub fn json(&self) -> Result<Option<Value>> {
        let text = std::str::from_utf8(&self.payload)
            .map_err(|e| Error::Decode(format!("payload WS không phải UTF-8: {e}")))?;
        if text.is_empty() {
            return Ok(None);
        }
        serde_json::from_str(text)
            .map(Some)
            .map_err(|e| Error::Decode(format!("payload WS không phải JSON: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encode_layout() {
        let f = Frame::new(1, 2, 1, &json!({"eventId": 1700000000000u64}));
        let b = f.encode();
        assert_eq!(&b[..4], &[1, 2, 0, 1]);
        assert_eq!(&b[4..], br#"{"eventId":1700000000000}"#);
        // cmd > 255: little-endian
        let b = Frame::new(1, 511, 1, &json!({})).encode();
        assert_eq!(&b[..4], &[1, 0xFF, 0x01, 1]);
    }

    #[test]
    fn decode_roundtrip() {
        let f = Frame::new(1, 3000, 0, &json!({"a": [1, "x"]}));
        let back = Frame::decode(&f.encode()).unwrap();
        assert_eq!(back, f);
        assert_eq!(back.cmd, 3000);
        assert_eq!(back.json().unwrap().unwrap()["a"][1], "x");
    }

    #[test]
    fn decode_bad_input() {
        assert!(Frame::decode(&[1, 2, 3]).is_err());
        let empty = Frame::decode(&[1, 1, 0, 1]).unwrap();
        assert!(empty.json().unwrap().is_none());
        let junk = Frame::decode(&[1, 1, 0, 1, b'{', b'x']).unwrap();
        assert!(junk.json().is_err());
        let bad_utf8 = Frame::decode(&[1, 1, 0, 1, 0xFF, 0xFE]).unwrap();
        assert!(bad_utf8.json().is_err());
    }
}
