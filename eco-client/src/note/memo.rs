//! What the player writes down about a monster, in a file for each.
//!
//! From eco.exe: the field in `0x7963e0`, its button `0x798ed0`, reading `0x79bc60` and writing `0x79bea0`.
//!
//! The files are next to the settings of this client and not in `monstertext` of the game, which it only reads.

use crate::ui::{Control, Input, Kind, Painter, Sheet, Window};
use std::path::PathBuf;

pub const BUTTON: u16 = 0x2857;
const TEXT: u16 = 0x280A;
const PLACE: [i32; 4] = [465, 422, 693, 551];
const LETTERS: usize = 512;

#[derive(Default)]
pub struct Memo {
    pub folder: PathBuf,
    pub editing: bool,
    monster: u32,
    /// What was read, until the field has it.
    read: Option<String>,
}

impl Memo {
    fn file(&self) -> PathBuf {
        self.folder.join(format!("MonsterId_{}.txt", self.monster))
    }

    /// The one about another monster; none is as good as an empty one.
    /// TODO: the file is read at once, give it to the loader when one is larger than 1 KB.
    pub fn turn_to(&mut self, monster: u32) {
        (self.monster, self.editing) = (monster, false);
        let bytes = std::fs::read(self.file()).unwrap_or_default();
        let units = bytes.chunks_exact(2);
        let units: Vec<_> = units.map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        let text = String::from_utf16_lossy(&units).replace('\r', "");
        self.read = Some(text.trim_start_matches('\u{FEFF}').to_owned());
    }

    fn write(&self, text: &str) -> std::io::Result<()> {
        let units = "\u{FEFF}".encode_utf16().chain(text.encode_utf16());
        let bytes: Vec<u8> = units.flat_map(u16::to_le_bytes).collect();
        std::fs::create_dir_all(&self.folder)?;
        std::fs::write(self.file(), bytes)
    }

    /// The button: writing begins, or ends and is kept. False if it could not be.
    pub fn toggle(&mut self, window: &mut Window) -> bool {
        self.editing = !self.editing;
        let Some(Kind::Input(input)) = window.control(TEXT).map(|c| &mut c.kind) else {
            return true;
        };
        input.off = !self.editing;
        let kept = self.editing || self.write(&input.text()).is_ok();
        window.focus_on(if self.editing { TEXT } else { BUTTON });
        kept
    }

    /// The field goes on as it is, as nobody else knows how far it was read.
    pub fn controls(&mut self, window: &mut Window, painter: &Painter) -> [Control; 2] {
        let [left, top, right, bottom] = PLACE;
        let new = || {
            let mut input = Input::several(LETTERS, (right - left, bottom - top), &painter.small);
            (input.off, input.bare, input.color) = (true, true, Some(0xFF00_0000));
            Kind::Input(input)
        };
        let focused = window.focused_id() == Some(TEXT);
        let mut old = window.control(TEXT);
        if let (Some(text), Some(Kind::Input(input))) =
            (&self.read, old.as_mut().map(|c| &mut c.kind))
        {
            input.set(text);
            (input.off, self.read) = (true, None);
        }
        let kind = match old.filter(|_| !focused) {
            Some(control) => std::mem::replace(&mut control.kind, Kind::Check(false)),
            None => new(),
        };
        let rect = PLACE;
        let button = Control::button(BUTTON, [673, 404, 14, 14], Sheet::Worlds, (0, 238));
        [
            Control {
                id: TEXT,
                rect,
                kind,
            },
            button.looks([0, 10, 20, 30, 0]),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_memo_is_kept() {
        let folder = std::env::temp_dir().join(format!("eco-memo-{}", std::process::id()));
        let mut memo = Memo {
            folder: folder.clone(),
            ..Default::default()
        };
        memo.turn_to(10_000_000);
        assert_eq!(memo.read.as_deref(), Some(""));
        memo.write("Slow,\nあおい").unwrap();
        let bytes = std::fs::read(folder.join("MonsterId_10000000.txt")).unwrap();
        assert_eq!(bytes[..4], [0xFF, 0xFE, b'S', 0]);
        memo.turn_to(2);
        assert_eq!(memo.read.as_deref(), Some(""));
        memo.turn_to(10_000_000);
        assert_eq!(memo.read.as_deref(), Some("Slow,\nあおい"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
