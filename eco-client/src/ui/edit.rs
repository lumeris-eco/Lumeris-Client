//! What is typed into a line, or into a field of several lines, and what of it is selected.
//!
//! From eco.exe: keys and lines `0x9ac910`, `0x9a4bc0` and `0x9a4c50`, what may go in `0x9a5960` and `0x9a5ce0`, selecting `0x9aa880`,
//! `0x9a89c0` and `0x9a7f40`, its bar `0x9acf00`.

use super::{Input, WHITE, grouped};
use crate::text::{LINE, SMALL, Text};
use crate::ui::Painter;
use std::ops::Range;
use winit::keyboard::NamedKey;

const BAR: u32 = 0x8000_00FF;
/// While something else has the keys.
const FAINT: u32 = 0xB065_9CE1;
/// How much of an empty line shows as selected.
const EMPTY: i32 = 5;

impl Input {
    /// Several lines in a place of this size. They break at any letter.
    pub fn several(max: usize, (w, h): (i32, i32), text: &Text) -> Self {
        let mut input = Self {
            ascii: false,
            wide: w - 8,
            ..Self::plain(max, text)
        };
        input.view = (h / input.high()).max(1) as usize;
        input
    }

    fn high(&self) -> i32 {
        if self.fine { SMALL } else { LINE }
    }

    /// Its lines, as they are broken.
    fn lines(&self) -> Vec<Range<usize>> {
        let (mut lines, mut start, mut x) = (Vec::new(), 0, 0);
        for (i, &c) in self.text.iter().enumerate().filter(|_| self.view > 0) {
            if c == '\n' {
                lines.push(start..i);
                (start, x) = (i + 1, 0);
                continue;
            }
            let width = self.width(c);
            if x + width > self.wide && i > start {
                lines.push(start..i);
                (start, x) = (i, 0);
            }
            x += width;
        }
        lines.push(start..self.text.len());
        lines
    }

    /// The line that has the caret. Where a line is broken, that is the upper one.
    fn line_of(lines: &[Range<usize>], caret: usize) -> usize {
        lines.iter().take_while(|line| line.end < caret).count()
    }

    fn across(&self, letters: Range<usize>) -> i32 {
        self.text[letters].iter().map(|&c| self.width(c)).sum()
    }

    /// The gap in some letters that is nearest to `x`.
    pub(super) fn near(&self, letters: Range<usize>, x: i32) -> usize {
        let mut left = 0;
        let passed = self.text[letters.clone()].iter().take_while(|&&c| {
            let middle = left + self.width(c) / 2;
            left += self.width(c);
            middle <= x
        });
        letters.start + passed.count()
    }

    /// The mouse is held there, from the left and the top of the text. `extend`: what is selected goes on from where it began.
    pub(super) fn point(&mut self, (x, y): (i32, i32), extend: bool) {
        self.caret = if self.view == 0 {
            // Beside the left edge it goes on to what is out of view.
            self.gap(x).saturating_sub((x < 0).into())
        } else {
            let lines = self.lines();
            let line = self.first as i32 + y.div_euclid(self.high());
            let line = line.clamp(0, lines.len() as i32 - 1);
            self.near(lines[line as usize].clone(), x)
        };
        self.moved(extend);
    }

    pub(super) fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.text.len());
        self.moved(true);
    }

    /// What a password is never counts as selected, so that it cannot be copied.
    pub(super) fn moved(&mut self, extend: bool) {
        if !extend || self.plain.is_empty() {
            self.anchor = self.caret;
        }
        self.phase = 0.5;
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn selected(&self) -> Option<String> {
        let selection = self.selection();
        (!selection.is_empty()).then(|| self.text[selection].iter().collect())
    }

    /// Whether there was something to remove.
    fn remove(&mut self) -> bool {
        let selection = self.selection();
        self.caret = selection.start;
        self.anchor = self.caret;
        self.text.drain(selection).len() > 0
    }

    pub fn cut(&mut self) -> Option<String> {
        let text = self.selected();
        self.remove();
        text
    }

    fn takes(&self, c: char) -> bool {
        (c.is_ascii() || !self.ascii) && (c.is_ascii_digit() || !self.digits)
    }

    /// Whether the letter went in, or never could.
    pub(super) fn typed(&mut self, c: char) -> bool {
        let c = if c == '\r' && self.view > 0 { '\n' } else { c };
        let breaks = c == '\n' && self.view > 0;
        if !breaks && (c.is_control() || !self.takes(c))
            || self.money && c == '0' && self.selection().start == 0
        {
            return true;
        }
        self.remove();
        let size = |c: &char| 1 + usize::from(self.bytes && !c.is_ascii());
        if self.text.iter().map(size).sum::<usize>() + size(&c) > self.max {
            return false;
        }
        self.text.insert(self.caret, c);
        if self.most > 0 && self.lines().len() > self.most {
            self.text.remove(self.caret);
            return false;
        }
        self.caret += 1;
        self.anchor = self.caret;
        true
    }

    /// All of it or nothing goes through the test, and then as much as there is room for goes in.
    pub(super) fn paste(&mut self, text: &str) {
        let passes = |c| matches!(c, '\n' | '\r' | '\x08') || self.takes(c);
        if text.is_empty() || !text.chars().all(passes) {
            return;
        }
        self.remove();
        let mut letters = text.chars().filter(|c| *c != '\r');
        while letters.next().is_some_and(|c| self.typed(c)) {}
    }

    pub(super) fn key(&mut self, key: NamedKey, shift: bool, control: bool) {
        let end = self.text.len();
        let several = self.view > 0;
        match key {
            NamedKey::Delete if self.selection().is_empty() => {
                if self.caret < end {
                    self.text.remove(self.caret);
                }
                return;
            }
            NamedKey::Backspace if self.selection().is_empty() => {
                if self.caret > 0 {
                    self.caret -= 1;
                    self.text.remove(self.caret);
                }
                self.anchor = self.caret;
                return;
            }
            NamedKey::Delete | NamedKey::Backspace => {
                self.remove();
                return;
            }
            NamedKey::ArrowLeft => self.caret = self.caret.saturating_sub(1),
            NamedKey::ArrowRight => self.caret = (self.caret + 1).min(end),
            NamedKey::Home if several && !control => {
                let before = &self.text[..self.caret];
                self.caret = before.iter().rposition(|c| *c == '\n').map_or(0, |n| n + 1);
            }
            NamedKey::End if several && !control => {
                let after = self.text[self.caret..].iter();
                self.caret += after.take_while(|c| **c != '\n').count();
            }
            NamedKey::Home => self.caret = 0,
            NamedKey::End => self.caret = end,
            NamedKey::ArrowUp => self.climb(-1),
            NamedKey::ArrowDown => self.climb(1),
            NamedKey::PageUp => self.climb(-(self.view as isize / 2).max(1)),
            NamedKey::PageDown => self.climb((self.view as isize / 2).max(1)),
            _ => return,
        }
        self.moved(shift);
    }

    /// The caret goes some lines down, and stays as far from the left as it can.
    fn climb(&mut self, by: isize) {
        let lines = self.lines();
        let line = Self::line_of(&lines, self.caret);
        let x = self.across(lines[line].start..self.caret);
        let to = line.saturating_add_signed(by).min(lines.len() - 1);
        if to != line {
            self.caret = self.near(lines[to].clone(), x);
        }
    }

    /// Brings the line of the caret into view.
    pub(super) fn follow_lines(&mut self) {
        let line = Self::line_of(&self.lines(), self.caret);
        self.first = self.first.clamp((line + 1).saturating_sub(self.view), line);
    }

    /// The wheel over several lines.
    pub(super) fn wheel(&mut self, rows: isize) {
        let last = self.lines().len().saturating_sub(self.view);
        self.first = self.first.saturating_add_signed(rows).min(last);
    }

    /// `at`: the left and the top of its place.
    pub(super) fn draw(&self, p: &mut Painter, at: (i32, i32), width: i32, focused: bool) {
        let (x, mut y) = (at.0 + 4, at.1);
        let several = self.view > 0;
        let lines: Vec<_> = if several {
            self.lines()
                .into_iter()
                .skip(self.first)
                .take(self.view)
                .collect()
        } else {
            y += 3;
            std::iter::once(self.first..self.first + self.fit(width)).collect()
        };
        let selection = self.selection();
        let caret_line = match several {
            true => Self::line_of(&self.lines(), self.caret).checked_sub(self.first),
            false => Some(0),
        };
        for (n, letters) in lines.into_iter().enumerate() {
            let shown = &self.text[letters.clone()];
            let line = if self.money {
                grouped(shown)
            } else if self.plain.is_empty() {
                "*".repeat(shown.len())
            } else {
                shown.iter().collect()
            };
            let text = if self.fine { &mut p.small } else { &mut p.text };
            // Commas are not in the text itself.
            let before = |i: usize| match self.money {
                true => {
                    let after = grouped(&self.text[i..letters.end.max(i)]).len();
                    text.width(&line[..line.len().saturating_sub(after)])
                }
                false => self.across(letters.start..i),
            };
            let caret = (caret_line == Some(n)).then(|| before(self.caret));
            let (from, to) = (
                selection.start.max(letters.start),
                selection.end.min(letters.end),
            );
            let some = from < to || letters.is_empty() && selection.contains(&from);
            let ends = some.then(|| (before(from), before(to.max(from))));
            text.draw(&mut p.ui, (x, y), &line, self.color.unwrap_or(WHITE), true);
            if let Some((left, right)) = ends {
                let right = if letters.is_empty() { EMPTY } else { right };
                let color = if focused { BAR } else { FAINT };
                let bar = [x + left, y, x + right, y + self.high()];
                p.ui.fill(bar, color);
            }
            if let Some(caret) = caret.filter(|_| focused && self.phase >= 0.5) {
                let x = x + caret - (text.advance('|') >> 1);
                text.draw(&mut p.ui, (x, y), "|", self.color.unwrap_or(WHITE), false);
            }
            y += self.high();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letters are 10 wide.
    fn field(view: usize) -> Input {
        Input {
            max: 20,
            plain: vec![10; 128],
            wide: 40,
            view,
            ..Default::default()
        }
    }

    #[test]
    fn selecting_and_pasting() {
        let mut input = field(0);
        input.set("one two");
        input.key(NamedKey::Home, false, false);
        for _ in 0..3 {
            input.key(NamedKey::ArrowRight, true, false);
        }
        assert_eq!(input.selected().as_deref(), Some("one"));
        input.paste("12\r\n3");
        assert_eq!(input.text(), "123 two");
        assert_eq!(input.selected(), None);
        // The mouse from the second letter to beyond the end, and back to the left.
        input.point((12, 5), false);
        input.point((500, 5), true);
        assert_eq!(input.cut().as_deref(), Some("23 two"));
        assert_eq!((input.text(), input.cut()), ("1".to_owned(), None));
        input.select_all();
        input.typed('x');
        assert_eq!(input.text(), "x");
        // One wrong letter keeps all out, and too many are cut.
        input.digits = true;
        input.select_all();
        input.paste("12a");
        assert_eq!(input.text(), "x");
        input.paste(&"7".repeat(30));
        assert_eq!(input.text(), "7".repeat(20));
    }

    #[test]
    fn a_password_cannot_be_copied() {
        let mut input = field(0);
        input.plain.clear();
        input.star = 10;
        input.paste("secret");
        input.select_all();
        input.key(NamedKey::Home, true, false);
        input.point((0, 0), false);
        input.point((99, 0), true);
        assert_eq!((input.selected(), input.cut()), (None, None));
        assert_eq!(input.text().len(), 6);
    }

    #[test]
    fn several_lines() {
        let mut input = field(2);
        for c in "abcdef\rg".chars() {
            assert!(input.typed(c));
        }
        // Broken after four letters.
        assert_eq!(input.lines(), [0..4, 4..6, 7..8]);
        input.follow_lines();
        assert_eq!(input.first, 1);
        input.key(NamedKey::ArrowUp, false, false);
        assert_eq!(input.caret, 5);
        input.key(NamedKey::Home, false, false);
        assert_eq!(input.caret, 0);
        input.key(NamedKey::ArrowDown, true, false);
        assert_eq!(input.selected().as_deref(), Some("abcd"));
        input.key(NamedKey::End, false, true);
        input.key(NamedKey::PageUp, false, false);
        input.follow_lines();
        assert_eq!((input.caret, input.first), (5, 1));
        // The first line in view is the second.
        input.point((1, 15), false);
        assert_eq!(input.caret, 7);
        input.key(NamedKey::Backspace, false, false);
        assert_eq!(input.text(), "abcdefg");
        // No more lines than there may be, and wide letters count twice.
        input.most = 2;
        assert!(input.typed('h') && !input.typed('\r'));
        (input.most, input.bytes, input.max) = (0, true, 9);
        assert!(!input.typed('é') && input.typed('i') && !input.typed('j'));
    }
}
