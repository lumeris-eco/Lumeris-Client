//! Game data tables (`xls/table`, `.csv`), as the client's reader `0x9b97b0` takes them.

use encoding_rs::SHIFT_JIS;
use std::collections::HashMap;

/// Lines that start with `#` are comments.
fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let lines = bytes.split(|&b| b == b'\n');
    let lines = lines.map(|l| l.strip_suffix(b"\r").unwrap_or(l));
    lines.filter(|l| !l.is_empty() && l[0] != b'#')
}

/// Rows of cells. Text is in code page 932, which all shipped tables ask for (`0x552660`).
pub fn parse_table(bytes: &[u8]) -> Vec<Vec<String>> {
    lines(bytes).map(cells).collect()
}

/// `strtable.csv`: the game's texts by key, `0x6322f0`. A text is what stands between the first two quotes.
pub fn parse_strings(bytes: &[u8]) -> HashMap<String, String> {
    let mut strings = HashMap::new();
    for line in lines(bytes) {
        let (line, _) = SHIFT_JIS.decode_without_bom_handling(line);
        let (key, value) = line.split_once(',').unwrap_or((&line, ""));
        let text = value.split('"').nth(1).unwrap_or_default();
        // The first one counts.
        let entry = strings.entry(key.to_owned());
        entry.or_insert_with(|| unescape(text));
    }
    strings
}

/// A plain list with a word in each line, `0x9affd0`. It has no comments.
pub fn parse_words(bytes: &[u8]) -> Vec<String> {
    let (text, _) = SHIFT_JIS.decode_without_bom_handling(bytes);
    let words = text.split(['\t', '\r', '\n']).filter(|w| !w.is_empty());
    words.map(str::to_owned).collect()
}

/// `$r` is a new line and `$$` a dollar; any other pair is dropped.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '$' => match chars.next() {
                Some('r') => out.push('\n'),
                Some('$') => out.push('$'),
                _ => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Splits at commas outside double quotes. Neither character can be the second byte of a Shift-JIS one.
fn cells(line: &[u8]) -> Vec<String> {
    let mut quoted = false;
    let cells = line.split(|&b| {
        quoted ^= b == b'"';
        b == b',' && !quoted
    });
    let text = cells.map(|c| SHIFT_JIS.decode_without_bom_handling(c).0);
    text.map(|t| t.trim_matches('"').to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_comments() {
        let table = parse_table(b"#a,b\r\n1,\"x, y\",,z\r\n\r\n2,\x83\x7D,w\n");
        assert_eq!(table[0], ["1", "x, y", "", "z"]);
        assert_eq!((table.len(), table[1][2].as_str()), (2, "w"));
        assert_eq!(table[1][1], "マ");
    }

    #[test]
    fn words() {
        assert_eq!(parse_words(b"#a\r\n\r\n\x83\x7D\tb c"), ["#a", "マ", "b c"]);
    }

    #[test]
    fn strings() {
        let s = parse_strings(b"#x,\"no\"\nA,\"\x83\x7D$r$$1$x, b\"\nA,\"second\"\nB,bare\n");
        assert_eq!(s["A"], "マ\n$1, b");
        assert_eq!((s.len(), s["B"].as_str()), (2, ""));
    }
}
