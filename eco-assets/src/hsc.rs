//! `map/hsc` entries: machines of a map that move by themselves, as text (`0x920d00`, `0x92c700`).
//!
//! No file has models inside of models, or uses the attributes `type="global"` and `"cell"`, so these are left out.

use crate::mrb::Name;

pub struct Machine {
    /// Its attr entry, without the ending.
    pub model: Name,
    /// Seconds until it starts over, or 0.
    pub every: f32,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Seconds after the start, and how long it takes.
    pub at: f32,
    pub lasts: f32,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Place([f32; 3]),
    /// Degrees about x, y and z; `more`: from where it is then, all the way round if need be.
    Turn {
        by: [f32; 3],
        more: bool,
    },
    /// How solid it is.
    Fade(f32),
    /// Its clip stops, or goes on.
    Pause(bool),
    /// Starts an effect in a slot, or stops the one there with 0.
    Effect(Name, u32),
}

/// The names and values within a tag.
fn attribute<'a>(tag: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let mut parts = tag.split(|&c| c == b'"');
    while let (Some(key), Some(value)) = (parts.next(), parts.next()) {
        let key = key.trim_ascii().strip_suffix(b"=").unwrap_or(key);
        let key = key.rsplit(u8::is_ascii_whitespace).next()?;
        if key.eq_ignore_ascii_case(name.as_bytes()) {
            return Some(value);
        }
    }
    None
}

fn number(tag: &[u8], name: &str) -> Option<f32> {
    std::str::from_utf8(attribute(tag, name)?)
        .ok()?
        .parse()
        .ok()
}

pub fn parse_machines(bytes: &[u8]) -> Vec<Machine> {
    let mut machines: Vec<Machine> = Vec::new();
    let (mut rest, mut event) = (bytes, 0.0);
    while let Some(start) = rest.iter().position(|&c| c == b'<') {
        rest = &rest[start + 1..];
        let end: &[u8] = if rest.starts_with(b"!--") {
            b"-->"
        } else {
            b">"
        };
        let Some(length) = rest.windows(end.len()).position(|w| w == end) else {
            break;
        };
        let tag = &rest[..length];
        rest = &rest[length + end.len()..];
        let name = tag.split(|c| c.is_ascii_whitespace() || *c == b'/').next();
        let or = |name, usual| number(tag, name).unwrap_or(usual);
        let three = || ["X", "Y", "Z"].map(|axis| or(axis, 0.0));
        let what = match name.unwrap_or_default().to_ascii_uppercase().as_slice() {
            b"MODEL" => {
                event = 0.0;
                machines.push(Machine {
                    model: attribute(tag, "file").unwrap_or_default().to_vec(),
                    every: or("loop", 0.0),
                    lines: Vec::new(),
                });
                continue;
            }
            b"EVENT" => {
                event = or("time", 0.0);
                continue;
            }
            // Of the closing `</EVENT>`: what comes next is there from the start.
            b"" => {
                event = 0.0;
                continue;
            }
            b"POS" => What::Place(three()),
            b"ROT" => What::Turn {
                by: three(),
                more: attribute(tag, "type").is_some_and(|t| t.eq_ignore_ascii_case(b"reg")),
            },
            b"FADE" => What::Fade(or("param", 1.0)),
            b"ANIM" => {
                What::Pause(attribute(tag, "pause").is_some_and(|p| p.eq_ignore_ascii_case(b"on")))
            }
            b"EFFECT" => What::Effect(
                attribute(tag, "name").unwrap_or_default().to_vec(),
                or("effect", 0.0) as u32,
            ),
            _ => continue,
        };
        if let Some(machine) = machines.last_mut() {
            machine.lines.push(Line {
                at: event + or("start", 0.0),
                lasts: or("end", 0.0),
                what,
            });
        }
    }
    machines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;

    #[test]
    fn trains_and_turntables() {
        let mut archive = open("map/hsc");
        let bytes = archive.read("10063100.xml").unwrap().unwrap();
        (0..bytes.len()).for_each(|n| drop(parse_machines(&bytes[..n])));
        let trains = parse_machines(&bytes);
        assert_eq!(trains.len(), 2);
        assert_eq!(
            (&trains[0].model[..], trains[0].every),
            (&b"26_kikansya02"[..], 360.0)
        );
        let line = |at, lasts, what| Line { at, lasts, what };
        assert_eq!(trains[0].lines[0], line(0.0, 0.0, What::Fade(0.0)));
        let there = What::Place([-8900.0, 1480.0, 4150.0]);
        assert_eq!(trains[0].lines[4], line(2.0, 25.0, there));
        let turn = What::Turn {
            by: [0.0, -90.0, 0.0],
            more: false,
        };
        assert_eq!(trains[0].lines[5], line(29.0, 0.01, turn));
        let smoke = What::Effect(b"kikansya01_01".to_vec(), 7111);
        assert_eq!(trains[0].lines[6], line(2.0, 0.0, smoke));
        let yard = parse_machines(&archive.read("10066000.xml").unwrap().unwrap());
        assert_eq!(yard.len(), 16);
        assert!(yard[0].lines.contains(&line(61.0, 0.0, What::Pause(true))));
        let more =
            |l: &Line| matches!(l.what, What::Turn { by: [_, y, _], more: true } if y == 900.0);
        assert_eq!(yard.iter().filter(|m| m.lines.iter().any(more)).count(), 8);
    }
}
