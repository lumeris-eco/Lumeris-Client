//! What is said meanwhile in a capture of the Ancient Ark and in a field of the main story: a window that nobody has to answer.
//!
//! From eco.exe: opening `0x573d10` and `0x574630`, another talk `0x573ac0` and `0x576730`, a page of it `0x576810` and `0x5758f0`, how many
//! are seen `0x575cb0` and `0x576260`, drawing `0x574f70`, faces `0x574bd0`, voices `0x5773d0`.
//! Left out: the recorder below the pages of the Ark (`0x574db0`), and the click on a face that says a page again (`0x575b60`).

use crate::actor::Loader;
use crate::gallery::Picture;
use crate::info::Texts;
use crate::look::{cell, number};
use crate::stall::scroll;
use crate::text::{BROWN, Text};
use crate::ui::{Art, Desktop, Font, Painter, SIZE, Sheet, Sprite, Window, caption};
use eco_assets::tex::Texture;
use eco_assets::vc::Voice;
use eco_render::ui::TextureId;
use std::collections::{HashMap, VecDeque};
use std::io::Result;

pub const WINDOW: u16 = 0x3B74;
/// Once it begins to speak.
pub const BEGINS: u32 = 2435;
/// The channel of the chat log.
pub const CHANNEL: i32 = -15;
const BAR: u16 = 1;
const WIDTH: i32 = 445;
/// Of one page, and how much each further one needs.
const HEIGHT: i32 = 160;
const PAGE: i32 = 140;
/// Seconds between two talks.
const PAUSE: f32 = 0.5;
const LETTERS: usize = 36;
const ROOM: i32 = 324;

/// A row of `storyfield_talk.csv` or `another_aa_talk.csv`.
#[derive(Clone)]
struct Page {
    face: (u32, u32),
    name: String,
    /// 0 is blue with the face on the left, 1 red with it on the right.
    side: u32,
    text: String,
    seconds: f32,
    /// 1 for a short one, 2 for a long one.
    voice: u32,
}

struct Talk {
    priority: u32,
    pages: Vec<Page>,
}

/// The tables: of the story and of the Ark.
#[derive(Default)]
pub struct Book([HashMap<u32, Talk>; 2]);

impl Book {
    pub fn open(table: &mut impl FnMut(&str) -> Result<Vec<Vec<String>>>) -> Result<Self> {
        let mut read = |name| {
            let mut talks: HashMap<u32, Talk> = HashMap::new();
            for r in table(name)? {
                let page = Page {
                    face: (number(&r, 1), number(&r, 2)),
                    name: cell(&r, 3).to_owned(),
                    side: number(&r, 4),
                    text: cell(&r, 5).to_owned(),
                    seconds: number(&r, 6) as f32 / 10.0,
                    voice: number(&r, 8),
                };
                let first = || Talk {
                    // That of the first page counts.
                    priority: number(&r, 7),
                    pages: Vec::new(),
                };
                let talk = talks.entry(number(&r, 0)).or_insert_with(first);
                talk.pages.push(page);
            }
            Ok::<_, std::io::Error>(talks)
        };
        Ok(Self([
            read("storyfield_talk.csv")?,
            read("another_aa_talk.csv")?,
        ]))
    }

    fn talk(&self, (story, id): (bool, u32)) -> Option<&Talk> {
        self.0[usize::from(!story)].get(&id)
    }
}

/// Where the next page is: its talk and its number.
struct Now {
    talk: (bool, u32),
    page: usize,
    seconds: f32,
}

/// What a page does when it comes.
pub struct Said {
    pub first: bool,
    pub name: String,
    pub text: String,
    pub voice: Option<Voice>,
}

pub struct Scene {
    now: Option<Now>,
    waiting: VecDeque<(bool, u32)>,
    pause: f32,
    /// All pages so far, with their lines.
    pages: Vec<(Page, Vec<String>)>,
    /// How many pages one sees at once, 0 to 3.
    seen: usize,
    /// The first page in sight, and whether it was moved here.
    first: usize,
    moved: bool,
    faces: HashMap<(u32, u32), Option<TextureId>>,
    fresh: Vec<((u32, u32), Texture)>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            now: None,
            waiting: VecDeque::new(),
            pause: 0.0,
            pages: Vec::new(),
            seen: 1,
            first: 0,
            moved: false,
            faces: HashMap::new(),
            fresh: Vec::new(),
        }
    }
}

fn face((who, look): (u32, u32)) -> Picture {
    Picture::Another(format!("{who:04}_{look:02}.png"))
}

/// The lines of a page, broken where the text says so and where they get too long.
fn lines(line: &str, text: &Text) -> Vec<String> {
    let mut lines = Vec::new();
    for part in line.split("$R") {
        let (mut line, mut width) = (String::new(), 0);
        for c in part.chars() {
            width += text.advance(c);
            if width >= ROOM || line.chars().count() >= LETTERS {
                lines.push(std::mem::take(&mut line));
                width = text.advance(c);
            }
            line.push(c);
        }
        lines.push(line);
    }
    lines.truncate(4);
    lines
}

impl Scene {
    /// Another talk. One that matters more breaks off what is said, and those that matter less do not wait any longer.
    pub fn hear(&mut self, talk: (bool, u32), book: &Book) {
        let Some(new) = book.talk(talk) else {
            return eprintln!("Percakapan {} tidak ada", talk.1);
        };
        let less = |other| book.talk(other).is_none_or(|t| t.priority < new.priority);
        if self.now.as_ref().is_some_and(|now| !less(now.talk)) {
            self.waiting.retain(|&other| !less(other));
            self.waiting.push_back(talk);
            return;
        }
        self.pause = 0.0;
        self.now = Some(Now {
            talk,
            page: 0,
            seconds: 0.0,
        });
    }

    /// Another map.
    pub fn leave(&mut self, desktop: &mut Desktop) {
        self.now = None;
        self.waiting.clear();
        self.pages.clear();
        self.first = 0;
        desktop.close(WINDOW);
    }

    /// `me`: the name of the player.
    pub fn update(&mut self, dt: f32, book: &Book, me: &str, text: &Text) -> Option<Said> {
        self.pause -= dt;
        if self.pause > 0.0 {
            return None;
        }
        let now = self.now.as_mut()?;
        now.seconds -= dt;
        if now.seconds > 0.0 {
            return None;
        }
        let Some(page) = book.talk(now.talk).and_then(|t| t.pages.get(now.page)) else {
            // The window stays with what was said.
            self.now = self.waiting.pop_front().map(|talk| Now {
                talk,
                page: 0,
                seconds: 0.0,
            });
            self.pause = PAUSE;
            return None;
        };
        now.page += 1;
        now.seconds = page.seconds;
        let line = now.page as u32;
        let (story, talk) = now.talk;
        let long = page.voice == 2;
        let voice = Voice::Line { talk, line, long };
        let lines = lines(&page.text.replace("<name>", me), text);
        let said = Said {
            first: line == 1,
            name: page.name.clone(),
            text: lines.concat().replace('\u{3000}', ""),
            // The story has none (`0x5773d0`).
            voice: (!story && matches!(page.voice, 1 | 2)).then_some(voice),
        };
        // Whoever reads older pages goes on with them, and a folded window stays so. Options of the original that no window of this client has
        // could change both (`AAATalkAlwaysNew`, `AAATalkAutoPop`).
        let at_end = self.first >= self.end();
        self.pages.push((page.clone(), lines));
        if at_end {
            (self.first, self.moved) = (self.end(), true);
        }
        Some(said)
    }

    /// The first page in sight when the newest one is.
    fn end(&self) -> usize {
        self.pages.len().saturating_sub(self.seen)
    }

    pub fn loaded(&mut self, which: &Picture, picture: &mut Option<Texture>) {
        let asked = self.faces.keys().find(|&&key| face(key) == *which);
        if let Some((&key, picture)) = asked.zip(picture.take_if(|_| asked.is_some())) {
            self.fresh.push((key, picture));
        }
    }

    pub fn command(&mut self, control: u16) {
        if control == SIZE {
            // The page at the bottom stays there (`0x575cb0`).
            let bottom = self.first + self.seen;
            self.seen = self.seen.checked_sub(1).unwrap_or(3);
            (self.first, self.moved) = (bottom.saturating_sub(self.seen), true);
        }
    }

    pub fn prepare(
        &mut self,
        desktop: &mut Desktop,
        texts: &Texts,
        loader: &Loader,
        painter: &mut Painter,
    ) {
        for (key, picture) in self.fresh.drain(..) {
            self.faces
                .insert(key, Some(painter.ui.add_smooth(&picture)));
        }
        if self.pages.is_empty() {
            return;
        }
        let (width, height) = match self.seen {
            0 => (200, HEIGHT - PAGE),
            n => (WIDTH, HEIGHT + PAGE * (n as i32 - 1)),
        };
        if desktop.window(WINDOW).is_none() {
            let (w, h) = desktop.size;
            desktop.open(Window {
                id: WINDOW,
                at: ((w - WIDTH) / 2, (h - HEIGHT) / 4),
                size: (width, height),
                title: Some(texts.get("GAME_ANOTHERTALK_WND").to_owned()),
                ..Default::default()
            });
        }
        let Some(window) = desktop.window(WINDOW) else {
            return;
        };
        if !std::mem::take(&mut self.moved) && self.seen > 0 {
            self.first = window.scrolled(BAR);
        }
        self.first = self.first.min(self.pages.len().saturating_sub(self.seen));
        let first = self.first;
        // It folds up to the right, where its button is.
        window.at.0 += window.size.0 - width;
        window.size = (width, height);
        window.art.clear();
        let mut controls = vec![caption(SIZE, width, 0, false)];
        if self.seen > 0 {
            let bar = [421, 45, 437, height - HEIGHT + 135];
            controls.push(scroll(BAR, bar, self.pages.len(), self.seen, first));
        }
        let shown = self.pages.iter().skip(first).take(self.seen);
        for (i, (page, lines)) in shown.enumerate() {
            let y = PAGE * i as i32;
            let (face_x, text_x) = if page.side == 1 { (320, 12) } else { (12, 110) };
            let picture = *self.faces.entry(page.face).or_insert_with(|| {
                loader.picture(face(page.face));
                None
            });
            if let Some(id) = picture {
                let (edge, ground) = match page.side {
                    0 => (0xFF00_00FF, 0xFFC0_C0FF),
                    1 => (0xFFFF_0000, 0xFFFF_C0C0),
                    _ => (0xFFFF_FFFF, 0xFFFF_FFDF),
                };
                let to = |by| [face_x - by, 45 + y - by, face_x + 90 + by, 135 + y + by];
                window.art.extend([
                    Art::Fill(to(3), edge),
                    Art::Fill(to(0), ground),
                    Art::Picture(id, to(0), [0, 0, 90, 90], u32::MAX),
                ]);
            }
            let field = |[l, t, r, b]: [i32; 4]| Art::Light([l - 2, t - 2 + y, r + 2, b + 2 + y]);
            window.art.push(field([12, 22, 412, 38]));
            window.art.push(field([text_x, 45, text_x + 300, 145]));
            let mut write = |at, text: &String| {
                let text = Art::Text(Font::Usual, at, text.clone(), BROWN, false);
                window.art.push(text);
            };
            write((12, 22 + y), &page.name);
            for (k, line) in lines.iter().enumerate() {
                write((text_x, 45 + y + 19 * k as i32), line);
            }
            if i > 0 {
                let y = 158 + y - PAGE;
                let right = if self.pages.len() > self.seen {
                    424
                } else {
                    444
                };
                let line = Sprite(Sheet::Frames, [16, 84, 16, 16]);
                window.art.push(Art::Stretch(line, [1, y, right, y + 16]));
            }
        }
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_assets::archive::Archive;
    use eco_assets::table::parse_table;
    use std::path::Path;

    fn book() -> Book {
        let mut archive = Archive::open(Path::new("../../data/xls/table")).unwrap();
        let mut table = |name: &str| Ok(parse_table(&archive.read(name)?.unwrap()));
        Book::open(&mut table).unwrap()
    }

    #[test]
    fn pages_follow_each_other() {
        let (book, text) = (book(), Text::open(crate::text::LINE).unwrap());
        let mut scene = Scene::default();
        scene.hear((true, 10_000), &book);
        scene.hear((true, 77), &book);
        // Three pages of 3, 4 and 2.5 seconds, and then the next talk after a while.
        scene.hear((true, 10_001), &book);
        let said = scene.update(0.1, &book, "Uji", &text).unwrap();
        assert_eq!((said.first, &*said.name), (true, "Emil"));
        assert!(said.voice.is_none() && scene.update(2.9, &book, "", &text).is_none());
        let said = scene.update(0.2, &book, "Uji", &text).unwrap();
        assert_eq!(
            said.text,
            "We'll have to beat every monsterbefore we can go farther."
        );
        assert_eq!(scene.pages[1].1.len(), 2);
        assert!(!said.first && scene.update(4.0, &book, "", &text).is_some());
        assert!(scene.update(2.6, &book, "", &text).is_none());
        assert!(scene.update(0.4, &book, "", &text).is_none());
        assert!(scene.update(0.2, &book, "", &text).unwrap().first);
    }

    #[test]
    fn older_pages_stay_in_sight() {
        let page = Page {
            face: (0, 0),
            name: String::new(),
            side: 0,
            text: String::new(),
            seconds: 1.0,
            voice: 0,
        };
        let talk = Talk {
            priority: 0,
            pages: vec![page; 5],
        };
        let book = Book([HashMap::new(), HashMap::from([(1, talk)])]);
        let text = Text::open(crate::text::LINE).unwrap();
        let mut scene = Scene::default();
        scene.hear((false, 1), &book);
        let next = |scene: &mut Scene| {
            scene.update(1.0, &book, "", &text).unwrap();
            scene.first
        };
        assert_eq!([next(&mut scene), next(&mut scene)], [0, 1]);
        // Folded it stays folded, and opens at its newest pages.
        scene.command(SIZE);
        assert_eq!((next(&mut scene), scene.seen), (3, 0));
        scene.command(SIZE);
        assert_eq!((scene.first, scene.seen), (0, 3));
        assert_eq!(next(&mut scene), 1);
        scene.first = 0;
        assert_eq!(next(&mut scene), 0);
    }

    #[test]
    fn what_matters_more_comes_first() {
        let page = Page {
            face: (0, 0),
            name: String::new(),
            side: 0,
            text: "<name>".into(),
            seconds: 5.0,
            voice: 2,
        };
        let talk = |priority| Talk {
            priority,
            pages: vec![page.clone(); 2],
        };
        let talks = [(1, talk(0)), (2, talk(1)), (3, talk(0)), (4, talk(1))];
        let (book, text) = (
            Book([HashMap::new(), HashMap::from(talks)]),
            Text::open(crate::text::LINE).unwrap(),
        );
        let mut scene = Scene::default();
        scene.hear((false, 1), &book);
        let said = scene.update(0.0, &book, "Uji", &text).unwrap();
        let long = Voice::Line {
            talk: 1,
            line: 1,
            long: true,
        };
        assert_eq!((&*said.text, said.voice), ("Uji", Some(long)));
        scene.hear((false, 3), &book);
        scene.hear((false, 2), &book);
        assert_eq!(scene.now.as_ref().unwrap().talk.1, 2);
        // 3 does not wait any longer.
        scene.hear((false, 4), &book);
        assert_eq!(scene.waiting, [(false, 4)]);
    }

    #[test]
    fn all_faces_have_files() {
        let book = book();
        let page = &book.talk((true, 10_000)).unwrap().pages[2];
        assert!(face(page.face).load(Path::new("../../data")).is_ok());
    }
}
