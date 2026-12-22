//! Arsip `.hed` (indeks) + `.dat` (isi). Dikonfirmasi di eco.exe via REA: pembaca record `0x9b1510`,
//! tabel nama `0x9b0bf0`.

use crate::lzw;
use std::collections::HashMap;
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

/// Satu arsip yang sudah dibuka: entry dicari lewat nama.
pub struct Archive {
    entries: HashMap<Vec<u8>, HedEntry>,
    dat: fs::File,
}

impl Archive {
    /// `path` tanpa akhiran, mis. `data/chara/mrb`.
    pub fn open(path: &Path) -> Result<Self> {
        let index = HedIndex::load(&path.with_extension("hed"))?;
        let mut dat = fs::File::open(path.with_extension("dat"))?;
        let bad = || Error::new(ErrorKind::InvalidData, "corrupt name table");
        let (first, rest) = index.entries.split_first().ok_or_else(bad)?;
        let table = first.read(&mut dat)?;
        let mut entries = HashMap::new();
        for (name, entry) in parse_name_table(&table).ok_or_else(bad)?.iter().zip(rest) {
            // Entry kosong dianggap tidak ada. Nama ganda dalam satu arsip: yang pertama dipakai (dugaan).
            if entry.size > 0 {
                entries.entry(name.to_ascii_uppercase()).or_insert(*entry);
            }
        }
        Ok(Self { entries, dat })
    }

    /// Isi entry, `None` jika tidak ada. Huruf besar/kecil tidak dibedakan, seperti di client (`0x9374b0`).
    pub fn read(&mut self, name: impl AsRef<[u8]>) -> Result<Option<Vec<u8>>> {
        let entry = self.entries.get(&name.as_ref().to_ascii_uppercase());
        entry.map(|e| e.read(&mut self.dat)).transpose()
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
    use crate::{anim, attr, ese, map, mapobj, mof, mrb, tex};

    // Data game asli: ../../data relatif dari eco-rs/eco-assets.
    const DATA: &str = "../../data";

    pub(crate) fn open(name: &str) -> Archive {
        Archive::open(&Path::new(DATA).join(name)).unwrap()
    }

    /// Of everything in it.
    pub(crate) fn names(name: &str) -> Vec<Vec<u8>> {
        open(name).entries.into_keys().collect()
    }

    fn open_index(name: &str) -> (HedIndex, fs::File) {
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

    /// Dekompresi semua entry di semua arsip (beberapa GB), dan baca semua model, material, dan tekstur: `cargo test --release -- --ignored`.
    #[test]
    #[ignore]
    fn every_entry_unpacks() {
        let mut all = Vec::new();
        archives(Path::new(DATA), &mut all);
        // Arsip terbesar dulu supaya beban antar-thread rata.
        all.sort_by_key(|h| fs::metadata(h.with_extension("dat")).unwrap().len());
        let queue = std::sync::Mutex::new(all);
        let counts = std::sync::Mutex::new(HashMap::<String, u32>::new());
        let work = || loop {
            let Some(hed) = queue.lock().unwrap().pop() else {
                break;
            };
            let idx = HedIndex::load(&hed).unwrap();
            let mut dat = fs::File::open(hed.with_extension("dat")).unwrap();
            let table = idx.entries[0].read(&mut dat).unwrap();
            let names = parse_name_table(&table).unwrap();
            let kind = hed.file_stem().unwrap().to_str().unwrap();
            for (i, e) in idx.entries.iter().enumerate() {
                let data = e
                    .read(&mut dat)
                    .unwrap_or_else(|x| panic!("{hed:?} {i}: {x}"));
                assert_eq!(data.len(), e.size as usize, "{hed:?} {i}");
                // Beberapa arsip tekstur berisi `desktop.ini` yang terselip.
                let stray = i > 0 && names.get(i - 1).is_some_and(|n| n.ends_with(b".ini"));
                if i == 0 || data.is_empty() || stray {
                    continue;
                }
                let parsed = match kind {
                    // Six entries are damaged or in an old form; the client refuses them too.
                    "anim" if anim::parse_clip(&data).is_none() => continue,
                    "anim" => true,
                    "mrb" => mrb::parse_model(&data).is_some(),
                    "attr" => attr::parse_attr(&data).is_some(),
                    "tex" => tex::parse_texture(&data).is_some(),
                    "map" => map::parse_map(&data).is_some(),
                    "otl" => mapobj::parse_kinds(&data).is_some(),
                    "mod" => mapobj::parse_objects(&data).is_some(),
                    "mof" => mof::parse_mof(&data).is_some(),
                    "ese" => ese::parse_ese(&data).is_some(),
                    _ => continue,
                };
                assert!(parsed, "{hed:?} {i}");
                *counts.lock().unwrap().entry(kind.to_owned()).or_insert(0) += 1;
            }
        };
        // Separuh core, supaya komputer tetap bisa dipakai.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(work);
            }
        });
        let counts = counts.into_inner().unwrap();
        assert_eq!((counts["mrb"], counts["anim"]), (13_294, 83_177));
        let maps = ["map", "otl", "mod", "mof", "ese"].map(|kind| counts[kind]);
        assert_eq!(maps, [1455, 647, 747, 533, 1158]);
    }

    #[test]
    fn known_entries_unpack_to_expected_content() {
        let (idx, mut dat) = open_index("chara/tex");
        let table = idx.entries[0].read(&mut dat).unwrap();
        let names = parse_name_table(&table).unwrap();
        assert_eq!((names.len(), names[0]), (4151, &b"00_00_00_00.tga"[..]));

        let (idx, mut dat) = open_index("shader/shader");
        assert!(
            idx.entries[1..]
                .iter()
                .any(|e| { e.compressed && e.read(&mut dat).unwrap().starts_with(b"ps.1.1") })
        );

        // Entry kecil yang kode terakhirnya ada di bit sisa: decoder yang berhenti saat input habis memotongnya.
        let (idx, mut dat) = open_index("map/eef");
        let e = idx.entries[562];
        assert_eq!((e.packed, e.size), (22, 38));
        assert_eq!(e.read(&mut dat).unwrap().len(), 38);
    }
}
