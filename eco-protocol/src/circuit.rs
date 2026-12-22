//! Header of the VCE library's "vecsv" circuit layer. The game does not use it on its login/map
//! connections; those use [`crate::frame`].

use crate::DecodeError;

/// Protocol magic (u16 at header offset 0). Anything else -> server logs
/// "vecsv: bad protocol".
pub const MAGIC: u16 = 0x0775;

/// Protocol version (u16 at offset 2). Client checks `== 2`.
pub const VERSION: u16 = 2;

/// Header size in bytes: u16 magic + u16 version + u32 id + u16 field + u16 subtype + u16 len.
pub const HEADER_LEN: usize = 14;

/// Max content length accepted by the client parser (`0x3FFF2`).
/// Max content length checked by the client parser (`0x3FFF2`; a u16 length
/// can never exceed it, so this bound only bites if the field is widened).
pub const MAX_CONTENT_LEN: u32 = 0x3_FFF2;

/// Header of the VCE library's "vecsv" circuit layer (14 bytes). NOT the login/map packet header: the
/// client never enables circuits on its game connections (see `PacketStream` for those).
///
/// ALL fields big-endian — confirmed from the client's own packet builder `FUN_00413b26`: magic/version/field/subtype/len
/// via `Ordinal_9` (htons), id via `Ordinal_8` (htonl).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub magic: u16,
    pub version: u16,
    /// u32 @4 — packet id / sequence (meaning unconfirmed; passed through to handlers).
    pub id: u32,
    /// u16 @8 — unused field observed in decompilation (channel/seq candidate).
    pub field: u16,
    /// u16 @10 — subtype selecting the recv handler (observed cases 0,1,2,4,6,8,10).
    pub subtype: u16,
    /// u16 @12 — content length in bytes (<= MAX_CONTENT_LEN).
    pub len: u16,
}

impl Header {
    /// Minimal valid client header: magic, version, empty content.
    pub fn hello() -> Self {
        Header {
            magic: MAGIC,
            version: VERSION,
            id: 0,
            field: 0,
            subtype: 0,
            len: 0,
        }
    }

    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0..2].copy_from_slice(&self.magic.to_be_bytes());
        b[2..4].copy_from_slice(&self.version.to_be_bytes());
        b[4..8].copy_from_slice(&self.id.to_be_bytes());
        b[8..10].copy_from_slice(&self.field.to_be_bytes());
        b[10..12].copy_from_slice(&self.subtype.to_be_bytes());
        b[12..14].copy_from_slice(&self.len.to_be_bytes());
        b
    }

    /// Parse a 14-byte header. Rejects what the client parser rejects:
    /// wrong magic, wrong version, oversized content length.
    pub fn decode(buf: &[u8]) -> Result<Self, DecodeError> {
        if buf.len() < HEADER_LEN {
            return Err(DecodeError::Short);
        }
        let h = Header {
            magic: u16::from_be_bytes([buf[0], buf[1]]),
            version: u16::from_be_bytes([buf[2], buf[3]]),
            id: u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]),
            field: u16::from_be_bytes([buf[8], buf[9]]),
            subtype: u16::from_be_bytes([buf[10], buf[11]]),
            len: u16::from_be_bytes([buf[12], buf[13]]),
        };
        if h.magic != MAGIC {
            return Err(DecodeError::BadProtocol);
        }
        if h.version != VERSION {
            return Err(DecodeError::BadVersion);
        }
        if u32::from(h.len) > MAX_CONTENT_LEN {
            return Err(DecodeError::BadContentLen);
        }
        Ok(h)
    }

    /// Full packet = header + content; encode helper for senders.
    pub fn packet(id: u32, subtype: u16, content: &[u8]) -> Vec<u8> {
        let len = u16::try_from(content.len()).expect("content fits the u16 length field");
        let mut out = Vec::with_capacity(HEADER_LEN + content.len());
        out.extend_from_slice(
            &Header {
                magic: MAGIC,
                version: VERSION,
                id,
                field: 0,
                subtype,
                len,
            }
            .encode(),
        );
        out.extend_from_slice(content);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_roundtrip() {
        let h = Header {
            magic: MAGIC,
            version: VERSION,
            id: 0xDEAD_BEEF,
            field: 7,
            subtype: 2,
            len: 42,
        };
        assert_eq!(Header::decode(&h.encode()).unwrap(), h);
    }

    #[test]
    fn header_rejects_bad_fields_like_client_parser() {
        let mut b = Header::hello().encode();
        assert_eq!(b[..4], [0x07, 0x75, 0x00, 0x02]); // big-endian on the wire
        b[0] = 0x00; // wrong magic -> bad protocol
        assert_eq!(Header::decode(&b), Err(DecodeError::BadProtocol));
        let mut b = Header::hello().encode();
        b[3] = 0x03; // wrong version
        assert_eq!(Header::decode(&b), Err(DecodeError::BadVersion));
        let mut b = Header::hello().encode();
        b[12..].copy_from_slice(&0xFFFFu16.to_be_bytes()); // u16 max never exceeds 0x3FFF2
        assert_eq!(Header::decode(&b).unwrap().len, 0xFFFF);
    }

    #[test]
    fn packet_encodes_header_plus_content() {
        let p = Header::packet(1, 3, b"abcd");
        assert_eq!(p.len(), HEADER_LEN + 4);
        let h = Header::decode(&p).unwrap();
        assert_eq!((h.id, h.subtype, h.len), (1, 3, 4));
        assert_eq!(&p[HEADER_LEN..], b"abcd");
    }
}
