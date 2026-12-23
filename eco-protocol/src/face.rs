//! An item that changes the face.
//!
//! From eco.exe: using it `0x8497f0`, the answer `0x8497b0`, the new face `0x849700`, the closed window `0x849650`.

use crate::DecodeError;
use crate::login::Body;

/// 0x1CF3: 0 if the item may be used, -1 if not.
pub fn parse(opcode: u16, packet: &[u8]) -> Result<Option<i8>, DecodeError> {
    match opcode {
        0x1CF3 => Ok(Some(Body::new(packet)?.uint(1)? as i8)),
        _ => Ok(None),
    }
}

/// 0x1CF2: the server is not told which item.
pub fn ask() -> Vec<u8> {
    vec![0x1C, 0xF2]
}

/// 0x1CF4: `item` is its number in the bag.
pub fn change(item: u32, face: u32) -> Vec<u8> {
    let face = (face as u16).to_be_bytes();
    [&[0x1C, 0xF4], &item.to_be_bytes()[..], &face].concat()
}

/// 0x1CF6
pub fn close() -> Vec<u8> {
    vec![0x1C, 0xF6]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_is_asked_for() {
        assert_eq!(parse(0x1CF3, &[0x1C, 0xF3, 0xFF]), Ok(Some(-1)));
        assert_eq!(parse(0x1CF5, &[0x1C, 0xF5, 0]), Ok(None));
        assert!(parse(0x1CF3, &[0x1C, 0xF3]).is_err());
        assert_eq!(change(9, 2057), [0x1C, 0xF4, 0, 0, 0, 9, 8, 9]);
    }
}
