//! Blok animasi/model `MRB`. Baru header dan nama tulang; keyframe dan mesh belum.

/// Entry animasi MRB (chara/anim).
///
/// Layout observed: `"MRB\0"` + 3×u32 (versi 9/10, jumlah blok, 1..3) + nama null-terminated
/// (pola slot `"00_00_111"`, kosong pada entry multi-blok) + padding nol + field size/count + tabel nama
/// tulang null-terminated (konvensi skeleton 3ds Max Biped: `Bip01 Pelvis`, `Bip01 Spine`, ...).
pub struct MrbAnimation<'a> {
    pub fields: [u32; 3],
    pub name: &'a str,
    pub bones: Vec<&'a str>,
}

/// Parse blok MRB pertama dari isi entry (dibatasi oleh field `size` internal).
/// None jika bukan blok MRB.
///
/// Header 48 byte (`"MRB\0"` + 3×u32 + nama di-padding nol), lalu u32 `size` di offset 48. Pada entry satu
/// blok, `size + 12` = ukuran entry; 3 dari 3.017 entry chara/anim multi-blok dan hanya blok pertamanya dibaca.
pub fn parse_mrb(bytes: &[u8]) -> Option<MrbAnimation<'_>> {
    if bytes.len() < 52 || &bytes[..4] != b"MRB\0" {
        return None;
    }
    let f = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let fields = [f(4), f(8), f(12)];
    let name_end = bytes[16..].iter().position(|&b| b == 0)? + 16;
    let name = std::str::from_utf8(&bytes[16..name_end]).ok()?;

    let end = (12 + f(48) as usize).min(bytes.len());
    let printable = |b: u8| (0x20..=0x7e).contains(&b);
    let mut bones = Vec::new();
    let mut i = name_end;
    while i < end {
        while i < end && !printable(bytes[i]) {
            i += 1;
        }
        if i >= end {
            break;
        }
        let start = i;
        while i < end && printable(bytes[i]) {
            i += 1;
        }
        if i < end
            && bytes[i] == 0
            && i - start >= 3
            && let Ok(s) = std::str::from_utf8(&bytes[start..i])
        {
            bones.push(s);
        }
    }
    Some(MrbAnimation {
        fields,
        name,
        bones,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;

    #[test]
    fn chara_anim_entries_are_mrb_blocks() {
        let (idx, mut dat) = open("chara/anim");
        let mut count = 0;
        for e in &idx.entries[1..] {
            let block = e.read(&mut dat).unwrap();
            let Some(anim) = parse_mrb(&block) else {
                continue;
            };
            count += 1;
            // Entry satu blok: field size di offset 48 cocok dengan ukuran entry.
            if anim.fields[1] == 1 {
                assert_eq!(block[48..52], (e.size - 12).to_le_bytes(), "{}", anim.name);
            }
            if count <= 3 {
                assert!(anim.bones.contains(&"Bip01 Pelvis"), "{}", anim.name);
            }
        }
        assert_eq!(count, 3017);
    }
}
