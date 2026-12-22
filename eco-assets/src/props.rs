//! Property list teks (`key = value`), dipakai entry model/material.

/// Property list gaya `clCSVParser` (confirmed dari dekomilasi `FUN_00526880`):
/// baris `key = value` (split pada `=` pertama) atau `[section]`; field dipisah
/// spasi/tab; key/value ≤ 255 byte; nilai mempertahankan spasi internal.
///
/// TODO: v1 hanya mengambil section pertama; upgrade ke
/// `Vec<(Option<&str>, Vec<(&str, &str)>)>` bila record multi-section dibutuhkan.
pub struct PropList<'a> {
    pub section: Option<&'a str>,
    pub props: Vec<(&'a str, &'a str)>,
}

fn trim_ws(s: &[u8]) -> &[u8] {
    let ws = |b: u8| b == b' ' || b == b'\t' || b == b'\r';
    let start = s.iter().position(|&b| !ws(b)).unwrap_or(s.len());
    let end = s.iter().rposition(|&b| !ws(b)).map(|i| i + 1).unwrap_or(0);
    &s[start..end.max(start)]
}

pub fn parse_props(bytes: &[u8]) -> Option<PropList<'_>> {
    if bytes.is_empty() {
        return None;
    }
    let mut section = None;
    let mut props = Vec::new();
    for raw in bytes.split(|&b| b == b'\n') {
        let line = trim_ws(raw);
        if line.is_empty() {
            continue;
        }
        if line.first() == Some(&b'[') {
            if section.is_none()
                && let Some(close) = line.iter().position(|&b| b == b']')
            {
                section = std::str::from_utf8(&line[1..close]).ok();
            }
            continue;
        }
        if let Some(eq) = line.iter().position(|&b| b == b'=')
            && let (Ok(k), Ok(v)) = (
                std::str::from_utf8(trim_ws(&line[..eq])),
                std::str::from_utf8(trim_ws(&line[eq + 1..])),
            )
        {
            props.push((k, v));
        }
    }
    Some(PropList { section, props })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_parse_key_value_and_section() {
        let input =
            b"[Chara]\nModel = dxg\n\tAmbient = 1.0 0.5 0.2\r\nDiffuse=0.8\n\nName = 00_00_111\n";
        let p = parse_props(input).unwrap();
        assert_eq!(p.section, Some("Chara"));
        assert_eq!(p.props.len(), 4);
        assert_eq!(p.props[0], ("Model", "dxg"));
        assert_eq!(p.props[1], ("Ambient", "1.0 0.5 0.2"));
        assert_eq!(p.props[2], ("Diffuse", "0.8"));
        assert_eq!(p.props[3], ("Name", "00_00_111"));
    }
}
