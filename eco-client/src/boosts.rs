//! The row of icons of the items that help for a while, with the god soul at its end.
//!
//! From eco.exe: `0x86f2f0`, `0x8f1600`, the god soul `0x822310`, the window `0x6527c0` and `0x6524d0`, what is left `0x8e7ee0`, tips `0x651f90`.

use crate::actor::Loader;
use crate::info::Texts;
use crate::look::Tables;
use crate::stock::Stock;
use crate::ui::{Art, Control, Desktop, Kind, Sheet, Slot, Sprite, Window};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const WINDOW: u16 = 0xE1A;
const HEIGHT: i32 = 40;
const DAY: u64 = 86_400;

#[derive(Default)]
pub struct Boosts {
    /// Slot, item and end, in the order in which they came.
    running: Vec<(u32, u32, Instant)>,
    /// Item 0 is one that was lifted. None before the first.
    soul: Option<(u32, Instant)>,
    /// It was still running when the row was made last.
    shows_soul: bool,
}

impl Boosts {
    /// `seconds`: what is left, none if it is over. At 0 the icon stays: only the server takes it away.
    /// TODO: the original then asks whether to buy the item again. No server here sells it.
    pub fn hear(&mut self, slot: u32, item: u32, seconds: Option<u32>, now: Instant) {
        match (seconds, self.running.iter_mut().find(|one| one.0 == slot)) {
            (None, _) => self.running.retain(|one| one.0 != slot),
            (Some(_), _) if item == 0 => {}
            (Some(left), Some(one)) => *one = (slot, item, end(now, left)),
            (Some(left), None) => self.running.push((slot, item, end(now, left))),
        }
        self.fill(now);
    }

    /// The own god soul. Gives the line to say.
    pub fn soul(&mut self, item: u32, seconds: u32, now: Instant) -> Option<&'static str> {
        let first = self.soul.is_none();
        self.soul = Some((item, end(now, seconds)));
        self.fill(now);
        match (item, seconds) {
            (0, 0) => Some("GAME_GODSOUL_OFF"),
            _ => first.then_some("GAME_GODSOUL_ON"),
        }
    }

    fn fill(&mut self, now: Instant) {
        let soul = self.soul;
        self.shows_soul = soul.is_some_and(|(item, end)| item > 0 && now < end);
    }

    pub fn prepare(
        &self,
        desktop: &mut Desktop,
        stock: &mut Stock,
        tables: &Tables,
        texts: &Texts,
        loader: &Loader,
    ) {
        let soul = self.soul.filter(|_| self.shows_soul);
        let running = self.running.iter().map(|(_, item, end)| (*item, *end));
        let all: Vec<_> = running.chain(soul).collect();
        if all.is_empty() {
            return desktop.close(WINDOW);
        }
        if desktop.window(WINDOW).is_none() {
            desktop.put_behind(Window {
                id: WINDOW,
                at: (384, 56),
                bare: true,
                handle: Some([0, 0, 16, HEIGHT]),
                ..Default::default()
            });
        }
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        window.size = (32 * all.len() as i32 + 28, HEIGHT);
        let strip = Sprite(Sheet::Frames, [32, 84, 16, 16]);
        window.art = vec![Art::Stretch(strip, [0, 0, 16, HEIGHT])];
        window.controls.clear();
        for (n, (item, end)) in all.into_iter().enumerate() {
            let x = 20 + 32 * n as i32;
            let rect = [x, 4, x + 32, 36];
            let frame = Sprite(Sheet::Frames, [104, 0, 36, 36]);
            window.art.push(Art::Stretch(frame, rect));
            let picture = stock.picture(item, tables, loader);
            window.controls.push(Control {
                id: n as u16,
                rect,
                kind: Kind::Slot(Slot {
                    picture: picture.map(|(id, size)| (id, size, !0)),
                    tip: tip(item, end, tables, texts),
                    ..Default::default()
                }),
            });
        }
    }
}

/// A number that is too large for the clock counts as over.
fn end(now: Instant, seconds: u32) -> Instant {
    let end = now.checked_add(Duration::from_secs(seconds.into()));
    end.unwrap_or(now)
}

fn tip(item: u32, end: Instant, tables: &Tables, texts: &Texts) -> String {
    let left = end.saturating_duration_since(Instant::now()).as_secs();
    let mut lines = vec![remains(left, texts)];
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    if let (Some(zone), Ok(since)) = (zone(), since) {
        let date = date((since.as_secs() + left).saturating_add_signed(zone));
        lines.push(numbers(texts.get("GAME_LIMIT_DAY"), &date));
    }
    if let Some(row) = tables.items.get(&item) {
        lines.push(row.name.clone());
        lines.extend(Some(row.about.clone()).filter(|about| !about.is_empty()));
    }
    lines.join("\n")
}

fn remains(left: u64, texts: &Texts) -> String {
    let days = match left / DAY {
        0 => String::new(),
        n => format!("{n}{}", texts.get("MISC_DAY")),
    };
    let (h, m, s) = (left / 3600 % 24, left / 60 % 60, left % 60);
    let word = texts.get("GAME_REMAIN_TIME");
    format!("{word} {days}{h:02}:{m:02}:{s:02}")
}

/// Puts numbers where a text has `%d` or `%02d`.
fn numbers(text: &str, all: &[u64]) -> String {
    let mut parts = text.split('%');
    let mut line = parts.next().unwrap_or("").to_owned();
    for (part, n) in parts.zip(all) {
        let (width, rest) = part.split_once('d').unwrap_or(("", part));
        let width = width.parse().unwrap_or(0);
        line += &format!("{n:0width$}{rest}");
    }
    line
}

/// Year, month, day, hour and minute.
fn date(seconds: u64) -> [u64; 5] {
    // Counted from March of the year 0, so that leap days come last.
    let days = seconds / DAY + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (day - (153 * month + 2) / 5 + 1, (month + 2) % 12 + 1);
    let year = 400 * era + year + u64::from(month < 3);
    [year, month, day, seconds / 3600 % 24, seconds / 60 % 60]
}

/// Seconds that the clock here is ahead of the one of the world, once that is known.
/// TODO: from the program `date`, as it is now, so not on Windows and an hour off for a time beyond the change to summer time. Ask the
/// system when more needs it.
fn zone() -> Option<i64> {
    static ZONE: OnceLock<Option<i64>> = OnceLock::new();
    static ASKED: OnceLock<()> = OnceLock::new();
    ASKED.get_or_init(|| {
        std::thread::spawn(|| {
            let said = std::process::Command::new("date").arg("+%z").output();
            let said = said.ok().and_then(|o| String::from_utf8(o.stdout).ok());
            let _ = ZONE.set(said.and_then(|s| offset(s.trim())));
        });
    });
    ZONE.get().copied().flatten()
}

/// `+0730`
fn offset(text: &str) -> Option<i64> {
    let n: i64 = text.parse().ok()?;
    Some((n / 100 * 60 + n % 100) * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The example of the trace.
    #[test]
    fn icons_come_and_go() {
        let data = Path::new("../../data");
        let (tables, texts) = (Tables::open(data).unwrap(), Texts::open(data).unwrap());
        let loader = Loader::start(data.to_path_buf());
        let (mut desktop, mut stock) = (Desktop::default(), Stock::default());
        let mut boosts = Boosts::default();
        let (now, item) = (Instant::now(), 10_000_102);
        let mut row = |boosts: &Boosts| {
            boosts.prepare(&mut desktop, &mut stock, &tables, &texts, &loader);
            let window = desktop.window(WINDOW)?;
            let tips = window.controls.iter().map(|c| match &c.kind {
                Kind::Slot(slot) => (c.rect[0], slot.tip.clone()),
                _ => panic!(),
            });
            Some((window.size.0, tips.collect::<Vec<_>>()))
        };
        assert!(row(&boosts).is_none());
        assert_eq!(boosts.soul(item, 60, now), Some("GAME_GODSOUL_ON"));
        boosts.hear(1, item, Some(1800), now);
        boosts.hear(2, item, Some(0), now);
        boosts.hear(1, 10_000_103, Some(1800), now);
        boosts.hear(3, 0, Some(5), now);
        let (width, tips) = row(&boosts).unwrap();
        assert_eq!((width, tips.len(), tips[1].0), (124, 3, 52));
        // One that has run out stays, and the soul is the last.
        let start = texts.get("GAME_REMAIN_TIME");
        assert!(tips[1].1.starts_with(&format!("{start} 00:00:00\n")));
        assert!(tips[2].1.starts_with(&format!("{start} 00:00:")));
        assert!(tips[0].1.contains(&tables.items[&10_000_103].name));
        // Told again at every map, but said once.
        assert_eq!(boosts.soul(item, 50, now), None);
        assert_eq!(boosts.soul(0, 0, now), Some("GAME_GODSOUL_OFF"));
        assert_eq!(boosts.soul(item, 50, now), None);
        boosts.soul(0, 0, now);
        boosts.hear(1, item, None, now);
        assert_eq!(row(&boosts).unwrap().0, 60);
        boosts.hear(2, item, None, now);
        assert!(row(&boosts).is_none());
    }

    #[test]
    fn times_and_dates() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let day = texts.get("MISC_DAY");
        let left = remains(2 * DAY + 3 * 3600 + 4 * 60 + 5, &texts);
        assert!(left.ends_with(&format!(" 2{day}03:04:05")));
        assert_eq!(date(0), [1970, 1, 1, 0, 0]);
        assert_eq!(date(951_782_340), [2000, 2, 28, 23, 59]);
        assert_eq!(date(1_709_210_096), [2024, 2, 29, 12, 34]);
        assert_eq!(date(1_798_761_600), [2027, 1, 1, 0, 0]);
        let line = numbers("Ends: %04d-%02d-%02d %02d:%02d", &[2027, 1, 2, 3, 4]);
        assert_eq!(line, "Ends: 2027-01-02 03:04");
        assert_eq!(numbers(texts.get("GAME_LIMIT_DAY"), &[1; 5]).len(), 22);
        assert_eq!(
            (offset("+0730"), offset("-0330")),
            (Some(27_000), Some(-12_600))
        );
    }
}
