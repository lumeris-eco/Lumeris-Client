//! Game data tables (`xls/table`, `.csv`), as the client's reader `0x9b97b0` takes them.

/// Rows of cells. Lines that start with `#` are comments. Text is Shift-JIS, so cells that are not ASCII come out
/// damaged; names and numbers the client works with are ASCII.
pub fn parse_table(bytes: &[u8]) -> Vec<Vec<String>> {
    let lines = bytes.split(|&b| b == b'\n');
    let lines = lines.map(|l| l.strip_suffix(b"\r").unwrap_or(l));
    let lines = lines.filter(|l| !l.is_empty() && l[0] != b'#');
    lines.map(cells).collect()
}

/// Splits at commas outside double quotes. Neither character can be the second byte of a Shift-JIS one.
fn cells(line: &[u8]) -> Vec<String> {
    let mut quoted = false;
    let cells = line.split(|&b| {
        quoted ^= b == b'"';
        b == b',' && !quoted
    });
    let text = cells.map(String::from_utf8_lossy);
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
    }
}
