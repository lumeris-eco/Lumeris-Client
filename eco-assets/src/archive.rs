//! Arsip `.hed` (indeks) + `.dat` (isi). Dikonfirmasi di eco.exe via REA: pembaca record `0x9b1510`,
//! tabel nama `0x9b0bf0`.

use crate::lzw;
use std::fs;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::path::Path;

/// Satu record 12 byte di `.hed`: `u32 offset`, `u32 packed | flag bit 31`, `u32 size` (semua LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HedEntry {
    pub offset: u32,
    /// Ukuran di `.dat` (flag sudah dibuang).
    pub packed: u32,
    /// Bit 31: entry terkompresi LZW (lihat [`lzw`]).
    pub compressed: bool,
    /// Ukuran setelah dekompresi.
    pub size: u32,
}

/// Isi file `.hed`. Entry 0 adalah tabel nama ([`parse_name_table`]); nama ke-i milik entry i + 1.
/// Banyak arsip ditutup satu record nol tanpa nama.
pub struct HedIndex {
    pub entries: Vec<HedEntry>,
}

impl HedIndex {
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = fs::read(path)?;
        if bytes.len() % 12 != 0 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("hed size {} not a multiple of 12", bytes.len()),
            ));
        }
        let entries = bytes
            .chunks_exact(12)
            .map(|r| {
                let f = |i: usize| u32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
                HedEntry {
                    offset: f(0),
                    packed: f(4) & 0x7FFF_FFFF,
                    compressed: f(4) >> 31 == 1,
                    size: f(8),
                }
            })
            .collect();
        Ok(Self { entries })
    }
}

impl HedEntry {
    /// Baca entry ini dari `.dat` pasangannya, sudah didekompresi.
    pub fn read(&self, dat: &mut (impl Read + Seek)) -> Result<Vec<u8>> {
        // eco.exe membaca `size` byte untuk entry yang tidak terkompresi, dan mengabaikan `packed`.
        let len = if self.compressed {
            self.packed
        } else {
            self.size
        };
        dat.seek(SeekFrom::Start(self.offset.into()))?;
        let mut raw = Vec::new();
        dat.take(len.into()).read_to_end(&mut raw)?;
        if raw.len() != len as usize {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        if !self.compressed {
            return Ok(raw);
        }
        lzw::unpack(&raw, self.size as usize)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "corrupt LZW entry"))
    }
}

/// Tabel nama (entry 0 tiap arsip, setelah didekompresi): `u32 jumlah` + nama null-terminated.
/// Nama berupa byte mentah karena beberapa memakai Shift-JIS. None jika tabel terpotong.
pub fn parse_name_table(bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let (count, mut rest) = bytes.split_first_chunk::<4>()?;
    let mut names = Vec::new();
    for _ in 0..u32::from_le_bytes(*count) {
        let end = rest.iter().position(|&b| b == 0)?;
        names.push(&rest[..end]);
        rest = &rest[end + 1..];
    }
    Some(names)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // Data game asli: ../../data relatif dari eco-rs/eco-assets.
    const DATA: &str = "../../data";

    pub(crate) fn open(name: &str) -> (HedIndex, fs::File) {
        let base = Path::new(DATA).join(name);
        (
            HedIndex::load(&base.with_extension("hed")).unwrap(),
            fs::File::open(base.with_extension("dat")).unwrap(),
        )
    }

    fn archives(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                archives(&p, out);
            } else if p.extension().is_some_and(|x| x == "hed") {
                out.push(p);
            }
        }
    }

    /// Semua arsip: record di dalam `.dat`, dan tiap nama punya entry.
    #[test]
    fn every_archive_has_valid_records_and_names() {
        let mut all = Vec::new();
        archives(Path::new(DATA), &mut all);
        assert_eq!(all.len(), 124);
        for hed in all {
            let idx = HedIndex::load(&hed).unwrap();
            let mut dat = fs::File::open(hed.with_extension("dat")).unwrap();
            let len = dat.metadata().unwrap().len();
            for e in &idx.entries {
                assert!(u64::from(e.offset) + u64::from(e.packed) <= len, "{hed:?}");
                assert!(e.compressed || e.packed == e.size, "{hed:?}");
            }
            let table = idx.entries[0].read(&mut dat).unwrap();
            let names = parse_name_table(&table).unwrap().len();
            // Sisa satu record = record nol penutup.
            assert!(matches!(idx.entries.len() - names, 1 | 2), "{hed:?}");
        }
    }

    /// Dekompresi semua entry di semua arsip (beberapa GB): `cargo test --release -- --ignored`.
    #[test]
    #[ignore]
    fn every_entry_unpacks() {
        let mut all = Vec::new();
        archives(Path::new(DATA), &mut all);
        // Arsip terbesar dulu supaya beban antar-thread rata.
        all.sort_by_key(|h| fs::metadata(h.with_extension("dat")).unwrap().len());
        let queue = std::sync::Mutex::new(all);
        let work = || loop {
            let Some(hed) = queue.lock().unwrap().pop() else {
                break;
            };
            let idx = HedIndex::load(&hed).unwrap();
            let mut dat = fs::File::open(hed.with_extension("dat")).unwrap();
            for (i, e) in idx.entries.iter().enumerate() {
                let data = e
                    .read(&mut dat)
                    .unwrap_or_else(|x| panic!("{hed:?} {i}: {x}"));
                assert_eq!(data.len(), e.size as usize, "{hed:?} {i}");
            }
        };
        // Separuh core, supaya komputer tetap bisa dipakai.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(work);
            }
        });
    }

    #[test]
    fn known_entries_unpack_to_expected_content() {
        let (idx, mut dat) = open("chara/tex");
        let table = idx.entries[0].read(&mut dat).unwrap();
        let names = parse_name_table(&table).unwrap();
        assert_eq!((names.len(), names[0]), (4151, &b"00_00_00_00.tga"[..]));

        let (idx, mut dat) = open("shader/shader");
        assert!(
            idx.entries[1..]
                .iter()
                .any(|e| { e.compressed && e.read(&mut dat).unwrap().starts_with(b"ps.1.1") })
        );

        // Entry kecil yang kode terakhirnya ada di bit sisa: decoder yang berhenti saat input habis memotongnya.
        let (idx, mut dat) = open("map/eef");
        let e = idx.entries[562];
        assert_eq!((e.packed, e.size), (22, 38));
        assert_eq!(e.read(&mut dat).unwrap().len(), 38);
    }
}
