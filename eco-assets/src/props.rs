//! Property list teks: `[section]` dan baris `key = value`, dari `clCSVParser` (`0x526880`). Dipakai file material `.CT`.
//! Client membatasi key dan value 255 byte; di sini tidak dibatasi.

/// Baris sebelum `[section]` pertama masuk ke section tanpa nama.
#[derive(Default)]
pub struct Section<'a> {
    pub name: &'a str,
    pub props: Vec<(&'a str, &'a str)>,
}

impl<'a> Section<'a> {
    /// Nilai tanpa tanda kutip.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        let (_, value) = self.props.iter().find(|(k, _)| *k == key)?;
        Some(value.trim_matches('"'))
    }
}

/// Baris yang bukan UTF-8 (komentar Shift-JIS) dilewati.
pub fn parse_props(bytes: &[u8]) -> Vec<Section<'_>> {
    let mut sections = vec![Section::default()];
    for line in bytes.split(|&b| b == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let line = line.trim();
        if let Some((name, _)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            sections.push(Section {
                name,
                ..Default::default()
            });
        } else if let Some((key, value)) = line.split_once('=')
            && let Some(section) = sections.last_mut()
        {
            section.props.push((key.trim(), value.trim()));
        }
    }
    if sections[0].props.is_empty() {
        sections.remove(0);
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_parse_key_value_and_section() {
        let input = b"[Pass0]\nA = 1\n\tB = 1.0 0.5 0.2\r\nC=\"X\"\n\x82\xa0\n\n[Pass1]\nA = 2\n";
        let p = parse_props(input);
        assert_eq!((p.len(), p[0].name, p[1].name), (2, "Pass0", "Pass1"));
        assert_eq!(p[0].props[1], ("B", "1.0 0.5 0.2"));
        assert_eq!((p[0].get("C"), p[1].get("A")), (Some("X"), Some("2")));
        assert!(p[1].get("B").is_none() && parse_props(b"").is_empty());
    }
}
