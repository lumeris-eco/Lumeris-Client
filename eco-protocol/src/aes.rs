//! AES (Rijndael) block cipher — standard FIPS-197.
//!
//! Confirmed against eco.exe: `FUN_00418cc4` (T-tables T0..T3 = rotations of
//! `[2·S, S, S, 3·S]` over the standard AES S-box, all 256 entries verified
//! programmatically), `FUN_004198b8` (key sizes 128/192/256 bits, round keys
//! at ctx+0x50, key accepted as hex string), `FUN_00419c75` (mode dispatch
//! 1=ECB / 2=CBC / 3=CFB — client sessions init with `FUN_00419af0(ctx, 1, 0)`
//! → ECB).
//!
//! TODO: ECB only — the live capture confirms the client uses mode 1 with
//! zero padding (`pad_zero` in lib.rs). Add CBC/CFB when a session ever picks
//! mode 2/3 (the dispatch in FUN_00419c75 already supports them).

/// GF(2^8) multiply (reduction poly 0x1b) — S-box construction + key expansion.
const fn gmul(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut r) = (a, b, 0u8);
    let mut i = 0;
    while i < 8 {
        if b & 1 != 0 {
            r ^= a;
        }
        let hi = a & 0x80 != 0;
        a = a << 1;
        if hi {
            a ^= 0x1b;
        }
        b >>= 1;
        i += 1;
    }
    r
}

const fn build_sbox() -> [u8; 256] {
    let mut s = [0u8; 256];
    let mut x = 0;
    while x < 256 {
        // multiplicative inverse in GF(2^8) (0 has none → stays 0)
        let mut inv = 0u8;
        let mut i = 1u16;
        while i < 256 {
            if gmul(x as u8, i as u8) == 1 {
                inv = i as u8;
                break;
            }
            i += 1;
        }
        // affine transform: s = inv ^ rotl1 ^ rotl2 ^ rotl3 ^ rotl4, then ^ 0x63
        let mut b = inv;
        let mut r = inv;
        let mut k = 0;
        while k < 4 {
            b = b.rotate_left(1);
            r ^= b;
            k += 1;
        }
        s[x] = r ^ 0x63;
        x += 1;
    }
    s
}

const SBOX: [u8; 256] = build_sbox();

const fn build_inv_sbox() -> [u8; 256] {
    let s = build_sbox();
    let mut inv = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        inv[s[i] as usize] = i as u8;
        i += 1;
    }
    inv
}

const INV_SBOX: [u8; 256] = build_inv_sbox();

/// AES key schedule + block cipher. Key: 16, 24, or 32 bytes (AES-128/192/256).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aes {
    /// Round keys grouped per round (`round_keys[r]` = 4 BE words, r = 0..=nr).
    round_keys: Vec<[u32; 4]>,
    nr: usize,
}

impl Aes {
    pub fn new(key: &[u8]) -> Self {
        assert!(
            matches!(key.len(), 16 | 24 | 32),
            "AES key must be 16/24/32 bytes, got {}",
            key.len()
        );
        let nk = key.len() / 4;
        let nr = nk + 6;
        let mut w: Vec<u32> = Vec::with_capacity(4 * (nr + 1));
        for chunk in key.chunks(4) {
            w.push(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        let mut rcon = 1u32;
        while w.len() < 4 * (nr + 1) {
            let mut t = w[w.len() - 1];
            if w.len().is_multiple_of(nk) {
                // RotWord + SubWord + Rcon
                t = t.rotate_left(8);
                let mut bytes = t.to_be_bytes();
                for b in bytes.iter_mut() {
                    *b = SBOX[*b as usize];
                }
                t = u32::from_be_bytes(bytes) ^ (rcon << 24);
                rcon = gmul(rcon as u8, 2) as u32;
            } else if nk > 6 && w.len() % nk == 4 {
                // SubWord (AES-256 only)
                let mut bytes = t.to_be_bytes();
                for b in bytes.iter_mut() {
                    *b = SBOX[*b as usize];
                }
                t = u32::from_be_bytes(bytes);
            }
            w.push(w[w.len() - nk] ^ t);
        }
        let round_keys = w.chunks(4).map(|ch| [ch[0], ch[1], ch[2], ch[3]]).collect();
        Aes { round_keys, nr }
    }

    /// Encrypt one 16-byte block (ECB primitive).
    pub fn encrypt_block(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut s = *block;
        self.add_round_key(&mut s, 0);
        for r in 1..self.nr {
            for b in s.iter_mut() {
                *b = SBOX[*b as usize];
            }
            self.shift_rows(&mut s);
            self.mix_columns(&mut s);
            self.add_round_key(&mut s, r);
        }
        for b in s.iter_mut() {
            *b = SBOX[*b as usize];
        }
        self.shift_rows(&mut s);
        self.add_round_key(&mut s, self.nr);
        s
    }

    /// Decrypt one 16-byte block — direct inverse of `encrypt_block` using the
    /// same round keys: undo the final round (ARK, InvShiftRows, InvSubBytes),
    /// then rounds Nr-1..1 (ARK, InvMixColumns, InvShiftRows, InvSubBytes),
    /// then the initial AddRoundKey(0).
    pub fn decrypt_block(&self, block: &[u8; 16]) -> [u8; 16] {
        let mut s = *block;
        self.add_round_key(&mut s, self.nr);
        self.inv_shift_rows(&mut s);
        for b in s.iter_mut() {
            *b = INV_SBOX[*b as usize];
        }
        for r in (1..self.nr).rev() {
            self.add_round_key(&mut s, r);
            self.inv_mix_columns(&mut s);
            self.inv_shift_rows(&mut s);
            for b in s.iter_mut() {
                *b = INV_SBOX[*b as usize];
            }
        }
        self.add_round_key(&mut s, 0);
        s
    }

    fn add_round_key(&self, s: &mut [u8; 16], r: usize) {
        for c in 0..4 {
            let w = self.round_keys[r][c].to_be_bytes();
            s[4 * c] ^= w[0];
            s[4 * c + 1] ^= w[1];
            s[4 * c + 2] ^= w[2];
            s[4 * c + 3] ^= w[3];
        }
    }

    fn shift_rows(&self, s: &mut [u8; 16]) {
        let mut t = *s;
        for r in 0..4 {
            for c in 0..4 {
                t[4 * c + r] = s[4 * ((c + r) % 4) + r];
            }
        }
        *s = t;
    }

    fn inv_shift_rows(&self, s: &mut [u8; 16]) {
        let mut t = *s;
        for r in 0..4 {
            for c in 0..4 {
                t[4 * c + r] = s[4 * ((c + 4 - r) % 4) + r];
            }
        }
        *s = t;
    }

    fn mix_columns(&self, s: &mut [u8; 16]) {
        for c in 0..4 {
            let a = [s[4 * c], s[4 * c + 1], s[4 * c + 2], s[4 * c + 3]];
            s[4 * c] = gmul(a[0], 2) ^ gmul(a[1], 3) ^ a[2] ^ a[3];
            s[4 * c + 1] = a[0] ^ gmul(a[1], 2) ^ gmul(a[2], 3) ^ a[3];
            s[4 * c + 2] = a[0] ^ a[1] ^ gmul(a[2], 2) ^ gmul(a[3], 3);
            s[4 * c + 3] = gmul(a[0], 3) ^ a[1] ^ a[2] ^ gmul(a[3], 2);
        }
    }

    fn inv_mix_columns(&self, s: &mut [u8; 16]) {
        for c in 0..4 {
            let a = [s[4 * c], s[4 * c + 1], s[4 * c + 2], s[4 * c + 3]];
            s[4 * c] = gmul(a[0], 14) ^ gmul(a[1], 11) ^ gmul(a[2], 13) ^ gmul(a[3], 9);
            s[4 * c + 1] = gmul(a[0], 9) ^ gmul(a[1], 14) ^ gmul(a[2], 11) ^ gmul(a[3], 13);
            s[4 * c + 2] = gmul(a[0], 13) ^ gmul(a[1], 9) ^ gmul(a[2], 14) ^ gmul(a[3], 11);
            s[4 * c + 3] = gmul(a[0], 11) ^ gmul(a[1], 13) ^ gmul(a[2], 9) ^ gmul(a[3], 14);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyex::hex_decode;

    fn hex(s: &str) -> [u8; 16] {
        hex_decode(s).try_into().unwrap()
    }

    fn to_hex(b: &[u8; 16]) -> String {
        b.iter().map(|x| format!("{:02x}", x)).collect()
    }

    #[test]
    fn fips197_vectors_all_key_sizes() {
        // Ground truth generated with `openssl enc -aes-{128,192,256}-ecb -nopad`
        // (FIPS-197 appendix examples, key = 00 01 02 ... ).
        let pt = hex("00112233445566778899aabbccddeeff");
        let vectors: [(usize, &str); 3] = [
            (16, "69c4e0d86a7b0430d8cdb78070b4c55a"),
            (24, "dda97ca4864cdfe06eaf70a0ec0d7191"),
            (32, "8ea2b7ca516745bfeafc49904b496089"),
        ];
        for (key_len, expect) in vectors {
            let key: Vec<u8> = (0..key_len as u8).collect();
            let aes = Aes::new(&key);
            let ct = aes.encrypt_block(&pt);
            assert_eq!(to_hex(&ct), expect, "AES-{}", key_len * 8);
            assert_eq!(aes.decrypt_block(&ct), pt, "roundtrip AES-{}", key_len * 8);
        }
    }

    #[test]
    fn zero_key_vector_nist() {
        // NIST SP 800-38A: all-zero key + all-zero plaintext.
        let aes = Aes::new(&[0u8; 16]);
        assert_eq!(
            to_hex(&aes.encrypt_block(&[0u8; 16])),
            "66e94bd4ef8a2c3b884cfa59ca342b2e"
        );
    }

    #[test]
    fn sbox_matches_fips197() {
        // Spot-check a few canonical S-box entries (full table = build_sbox).
        assert_eq!(SBOX[0x00], 0x63);
        assert_eq!(SBOX[0x01], 0x7c);
        assert_eq!(SBOX[0x53], 0xed);
        assert_eq!(SBOX[0xff], 0x16);
        // INV_SBOX is the exact inverse permutation
        for (x, &s) in SBOX.iter().enumerate() {
            assert_eq!(INV_SBOX[s as usize], x as u8);
        }
    }
}
