//! Dekompresor entry `.dat` ber-flag bit 31: varian LZW (kamus pohon 8192 kode, node LRU dipakai ulang).
//! Port dari eco.exe `0x9d5ef0` (init `0x9d5e50`, bit reader `0x9d5da0`, tambah kamus `0x9d6150`).

/// Jumlah kode; juga dipakai sebagai nilai "kosong" untuk semua link, sama seperti di eco.exe.
const NIL: usize = 0x2000;
/// String kamus tidak pernah lebih panjang dari ini.
const MAX_DEPTH: usize = 100;

struct Bits<'a> {
    src: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    /// `n` bit berikutnya, MSB dulu. None jika input habis.
    fn take(&mut self, n: usize) -> Option<usize> {
        let mut v = 0;
        let mut need = n;
        while need > 0 {
            let byte = *self.src.get(self.pos / 8)? as usize;
            let left = 8 - self.pos % 8;
            let k = need.min(left);
            v = v << k | (byte >> (left - k) & ((1 << k) - 1));
            self.pos += k;
            need -= k;
        }
        Some(v)
    }
}

#[derive(Clone, Copy)]
struct Node {
    ch: u8,
    parent: usize,
    child: usize,
    next: usize,
    prev: usize,
    newer: usize,
    older: usize,
}

struct Dict {
    // NIL + 1 node: slot NIL menampung tulisan ke link kosong, seperti di eco.exe.
    nodes: Vec<Node>,
    len: usize,
    newest: usize,
    oldest: usize,
}

impl Dict {
    fn new() -> Self {
        let empty = Node {
            ch: 0,
            parent: NIL,
            child: NIL,
            next: NIL,
            prev: NIL,
            newer: NIL,
            older: NIL,
        };
        let mut nodes = vec![empty; NIL + 1];
        for (i, n) in nodes.iter_mut().take(0x100).enumerate() {
            n.ch = i as u8;
        }
        Dict {
            nodes,
            len: 0x100,
            newest: NIL,
            oldest: NIL,
        }
    }

    /// Sisipkan `v` ke daftar LRU tepat setelah `after` (NIL = paling lama).
    fn lru_insert(&mut self, v: usize, after: usize) {
        if self.newest == NIL {
            (self.nodes[v].newer, self.nodes[v].older) = (NIL, NIL);
            (self.newest, self.oldest) = (v, v);
            return;
        }
        let newer = if after == NIL {
            std::mem::replace(&mut self.oldest, v)
        } else {
            std::mem::replace(&mut self.nodes[after].newer, v)
        };
        if after == self.newest {
            self.newest = v;
        } else {
            self.nodes[newer].older = v;
        }
        (self.nodes[v].newer, self.nodes[v].older) = (newer, after);
    }

    fn lru_remove(&mut self, v: usize) {
        let Node { newer, older, .. } = self.nodes[v];
        if v == self.oldest {
            self.oldest = newer;
        } else {
            self.nodes[older].newer = newer;
        }
        self.nodes[newer].older = older;
    }

    /// Tulis string untuk `code` ke `out` dan tandai semua node-nya baru dipakai.
    fn expand(&mut self, code: usize, out: &mut Vec<u8>) {
        let start = out.len();
        let mut u = code;
        while u != NIL {
            if u >= 0x100 && u != self.newest {
                self.lru_remove(u);
                self.lru_insert(u, self.newest);
            }
            out.push(self.nodes[u].ch);
            u = self.nodes[u].parent;
        }
        out[start..].reverse();
    }

    /// Perpanjang string `parent` (panjang `depth`) dengan `s`, satu node per byte.
    fn add(&mut self, s: &[u8], mut parent: usize, depth: usize) {
        if parent == NIL {
            return;
        }
        for &c in s.iter().take(MAX_DEPTH.saturating_sub(depth)) {
            let mut v = self.nodes[parent].child;
            while v != NIL && self.nodes[v].ch != c {
                v = self.nodes[v].next;
            }
            if v == NIL {
                if self.len < NIL {
                    v = self.len;
                    self.len += 1;
                } else {
                    v = self.oldest;
                    if v == parent {
                        return;
                    }
                    self.lru_remove(v);
                    let Node {
                        parent: p,
                        next,
                        prev,
                        ..
                    } = self.nodes[v];
                    if prev == NIL {
                        self.nodes[p].child = next;
                    } else {
                        self.nodes[prev].next = next;
                    }
                    self.nodes[next].prev = prev;
                }
                let next = self.nodes[parent].child;
                self.nodes[v] = Node {
                    ch: c,
                    parent,
                    child: NIL,
                    next,
                    prev: NIL,
                    newer: NIL,
                    older: NIL,
                };
                self.nodes[next].prev = v;
                self.nodes[parent].child = v;
                let after = if parent < 0x100 {
                    self.newest
                } else {
                    self.nodes[parent].older
                };
                self.lru_insert(v, after);
            }
            parent = v;
        }
    }
}

/// Dekompresi `src` menjadi tepat `size` byte. None jika data rusak atau terpotong.
pub fn unpack(src: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut bits = Bits { src, pos: 0 };
    let mut dict = Dict::new();
    let (mut width, mut limit) = (1, 2);
    let (mut prev, mut prev_len) = (NIL, 0);
    let mut out = Vec::new();
    // Berhenti berdasarkan panjang output, bukan input habis: kode terakhir bisa masih ada di bit sisa.
    while out.len() < size {
        if dict.len - 0x100 >= limit {
            width += 1;
            limit *= 2;
        }
        let code = match bits.take(1)? {
            0 => bits.take(8)?,
            _ => bits.take(width)? + 0x100,
        };
        if code >= dict.len {
            return None;
        }
        let start = out.len();
        dict.expand(code, &mut out);
        dict.add(&out[start..], prev, prev_len);
        (prev, prev_len) = (code, out.len() - start);
    }
    out.truncate(size);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_and_dictionary_code() {
        // 0+'a', 0+'b', lalu 1+kode 0 (lebar 1) = "ab" yang baru masuk kamus.
        // 0 01100001 0 01100010 1 0 -> 00110000 10011000 10100000
        assert_eq!(unpack(&[0x30, 0x98, 0xA0], 4).unwrap(), b"abab");
    }

    #[test]
    fn rejects_truncated_and_invalid_input() {
        assert_eq!(unpack(&[0x30], 1), None); // literal terpotong
        assert_eq!(unpack(&[0x80], 1), None); // kode kamus saat kamus masih kosong
        assert_eq!(unpack(&[], 0), Some(vec![]));
    }
}
