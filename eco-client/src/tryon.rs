//! How another face, other hair or a motion would look, and the face that an item changes for good.
//!
//! From eco.exe: the window for faces `0x6cf400` and `0x6cf4f0`, its rows `0x6cf2f0`, its buttons `0x6d07b0`, what they show `0x6d1370`;
//! the one for hair `0x717120`, `0x715990` and `0x7173a0`, its buttons `0x7165f0`, what they show `0x718470`; the one for
//! motions `0x7a04b0` and `0x79f5a0`, its buttons `0x79fe30`, what it shows `0x7a06d0`.
//!
//! Not here: emotions, which no server sends, and learning a motion in its window. That the own character has a motion already is not
//! said, for no server tells it.

use crate::actor::{Body, Loader};
use crate::bag::{Bag, PARTS};
use crate::doll::{LEAST, MOTIONS, ZOOM, distance};
use crate::figure::{Canvas, Figure};
use crate::fitting::dress;
use crate::info::Texts;
use crate::item_info::INFO;
use crate::look::Tables;
use crate::stock::Deed;
use crate::text::{BROWN, Text};
use crate::ui::{
    Art, At, CANCEL, Command, Control, Desktop, Font, OK, Painter, Sheet, Sprite, Window, question,
    text,
};
use crate::values::Wearer;
use eco_assets::map::Map;
use eco_protocol::face;
use eco_protocol::item::WORN;
use eco_protocol::login::Character;
use eco_render::Renderer;

const FACE: u16 = 0x26DE;
const HAIR: u16 = 0xDB6;
const MOTIONS_WINDOW: u16 = 0xDCA;
/// Whether to use the item. The number is not from the client.
const ASK: u16 = 0x26EF;
pub const WINDOWS: [u16; 4] = [FACE, HAIR, MOTIONS_WINDOW, ASK];
/// The buttons have other numbers in the client.
const RESET: u16 = 0x60;
const MOTION: u16 = 0x61;
const NEARER: u16 = 0x62;
const FARTHER: u16 = 0x63;
/// And one more for each row.
const BACK: u16 = 0x70;
const NEXT: u16 = 0x80;

/// An item that changes the face.
pub const SWITCHER: u8 = 0x17;
const LINE: u32 = 0xFF2F_1E18;

/// The number, the kind and the colour of the eyes.
type Face = [u32; 3];

/// One look that the hair can have.
#[derive(Clone)]
pub struct Hair {
    pub style: u32,
    /// None is 0xFFFF.
    pub option: u32,
    /// Those with the same number are shown as one, with a choice of options.
    pub group: u32,
    pub names: [String; 2],
}

/// A motion that an item teaches.
#[derive(Clone)]
pub struct Motion {
    pub number: u16,
    pub name: String,
    pub repeats: bool,
}

enum What {
    /// `item`: the one in the bag that is used up, or nothing if it is only looked at.
    Face {
        item: Option<u32>,
        faces: Vec<Face>,
        at: usize,
    },
    Hair {
        name: String,
        groups: Vec<Vec<Hair>>,
        at: (usize, usize),
    },
    /// `begins`: the motion starts, or starts again.
    Motion {
        motions: Vec<Motion>,
        at: usize,
        begins: bool,
    },
}

struct Open {
    what: What,
    figure: Figure,
    motion: usize,
    /// The window with the button, which it goes with.
    from: u16,
}

/// With what each window is drawn into, for they have sizes of their own.
#[derive(Default)]
pub struct Tryon(Option<Open>, [Canvas; 3]);

/// Goes round, one on or back.
fn step(at: usize, on: bool, count: usize) -> usize {
    let count = count.max(1);
    (at + if on { 1 } else { count - 1 }) % count
}

/// The old faces have no colours, and every one counts by itself.
fn old(faces: &[Face]) -> bool {
    faces
        .iter()
        .any(|f| f[0] < 105 || matches!(f[0], 1001..=1999))
}

/// Another kind of face, or another colour of the same.
fn turn(faces: &[Face], at: usize, color: bool, on: bool) -> usize {
    let same = |n: usize| faces[n][1] == faces[at][1];
    let mut n = at;
    for _ in 0..faces.len() {
        n = step(n, on, faces.len());
        let found = match color {
            _ if old(faces) => true,
            true => same(n),
            // Going back it stops at the first colour of the kind.
            false => !same(n) && (on || faces[n][2] == 0),
        };
        if found {
            return n;
        }
    }
    at
}

impl What {
    fn window(&self) -> u16 {
        match self {
            Self::Face { .. } => FACE,
            Self::Hair { .. } => HAIR,
            Self::Motion { .. } => MOTIONS_WINDOW,
        }
    }

    fn size(&self) -> (i32, i32) {
        match self {
            Self::Face { .. } => (258, 520),
            Self::Hair { .. } => (339, 520),
            Self::Motion { .. } => (259, 520),
        }
    }

    /// Where the figure is.
    fn shown(&self) -> [i32; 4] {
        match self {
            Self::Face { .. } => [0, 16, 258, 410],
            Self::Hair { .. } => [2, 16, 337, 410],
            Self::Motion { .. } => [2, 16, 257, 410],
        }
    }

    /// The camera's height and angle. Titania are looked at from another height.
    fn aim(&self, titania: bool) -> (f32, f32) {
        match (self, titania) {
            (Self::Face { .. }, true) => (120.0, 0.174_53),
            (Self::Face { .. }, false) => (100.0, 0.0),
            (Self::Hair { .. }, true) => (133.0, 0.087_27),
            (Self::Hair { .. }, false) | (Self::Motion { .. }, _) => (112.0, 0.174_53),
        }
    }

    /// Places whose clothes would hide it.
    fn bares(&self, place: u8) -> bool {
        match self {
            Self::Face { .. } => matches!(place, 6..=9 | 18),
            Self::Hair { .. } => place == 6,
            Self::Motion { .. } => false,
        }
    }

    /// Its place in [`Tryon`].
    fn place(&self) -> usize {
        match self {
            Self::Face { .. } => 0,
            Self::Hair { .. } => 1,
            Self::Motion { .. } => 2,
        }
    }

    fn put_on(&self, look: &mut Character) {
        match self {
            Self::Face { faces, at, .. } => look.face = faces.get(*at).map_or(look.face, |f| f[0]),
            Self::Hair { groups, at, .. } => {
                if let Some(hair) = groups.get(at.0).and_then(|g| g.get(at.1)) {
                    (look.hair_style, look.wig) = (hair.style, hair.option);
                }
            }
            Self::Motion { .. } => {}
        }
    }

    fn turn(&mut self, row: u16, on: bool) {
        match self {
            Self::Face { faces, at, .. } if !faces.is_empty() => {
                *at = turn(faces, *at, row == 1, on);
            }
            Self::Hair { groups, at, .. } if row == 1 => *at = (step(at.0, on, groups.len()), 0),
            Self::Hair { groups, at, .. } => {
                at.1 = step(at.1, on, groups.get(at.0).map_or(0, Vec::len));
            }
            Self::Motion {
                motions,
                at,
                begins,
            } => (*at, *begins) = (step(*at, on, motions.len()), true),
            Self::Face { .. } => {}
        }
    }

    /// The motion once more, from its start.
    fn begin(&mut self) {
        if let Self::Motion { begins, .. } = self {
            *begins = true;
        }
    }

    /// The rows: what they are, what is chosen, and whether there is a choice.
    fn rows(&self, texts: &Texts) -> Vec<(String, String, bool)> {
        let word = |key: &str| texts.get(key).to_owned();
        match self {
            Self::Face { faces, at, .. } => {
                let face = faces.get(*at).copied().unwrap_or_default();
                let old = old(faces);
                let choice = match old {
                    true => faces.len() > 1,
                    false => faces.iter().any(|f| f[1] != face[1]),
                };
                let kind = (
                    word("GAME_FACECHANGEVIEW_TAIL"),
                    texts.face(face[0]),
                    choice,
                );
                let eyes = word(&format!("GAME_CHARABASE_EYE_{}", face[2]));
                let eyes = (word("GAME_FACECHANGEVIEW_EYE"), eyes, true);
                [Some(kind), Some(eyes).filter(|_| !old)]
                    .into_iter()
                    .flatten()
                    .collect()
            }
            Self::Hair { name, groups, at } => {
                let group = groups.get(at.0);
                let hair = group.and_then(|g| g.get(at.1));
                let [style, option] = hair.map_or(["-".into(), "-".into()], |h| h.names.clone());
                let name = if hair.is_some() { name } else { "-" };
                let rows = [
                    (name.to_owned(), false),
                    (style, groups.len() > 1),
                    (option, group.is_some_and(|g| g.len() > 1)),
                ];
                let tag = |n| word(&format!("GAME_HAIRTRYON_TAG{n}"));
                (0..).zip(rows).map(|(n, r)| (tag(n), r.0, r.1)).collect()
            }
            Self::Motion { motions, at, .. } => {
                let name = motions.get(*at).map_or("", |m| &m.name).to_owned();
                vec![(word("GAME_MOTIONTRY_TAG"), name, motions.len() > 1)]
            }
        }
    }
}

impl Tryon {
    /// Whether the item has a window here. `name`: of the item.
    pub fn try_on(
        &mut self,
        (kind, name): (u32, &str),
        from: u16,
        gender: u32,
        desktop: &mut Desktop,
        texts: &Texts,
    ) -> bool {
        let faces = texts.faces_of(kind);
        let what = if !faces.is_empty() {
            let (item, at) = (None, 0);
            What::Face { item, faces, at }
        } else if texts.has_hair(kind) {
            let mut groups: Vec<Vec<Hair>> = Vec::new();
            for hair in texts.hair_of(kind, gender) {
                match groups.iter_mut().find(|g| g[0].group == hair.group) {
                    Some(group) => group.push(hair.clone()),
                    None => groups.push(vec![hair.clone()]),
                }
            }
            let (name, at) = (name.to_owned(), (0, 0));
            What::Hair { name, groups, at }
        } else if !texts.motions_of(kind).is_empty() {
            let motions = texts.motions_of(kind).to_vec();
            let (at, begins) = (0, true);
            What::Motion {
                motions,
                at,
                begins,
            }
        } else {
            return false;
        };
        self.open(what, from, desktop, texts);
        true
    }

    /// The server lets an item of the bag change the face.
    pub fn change(&mut self, item: u32, kind: u32, desktop: &mut Desktop, texts: &Texts) {
        let (faces, at) = (texts.faces_of(kind), 0);
        if !faces.is_empty() {
            let item = Some(item);
            self.open(What::Face { item, faces, at }, INFO, desktop, texts);
        }
    }

    fn open(&mut self, what: What, from: u16, desktop: &mut Desktop, texts: &Texts) {
        WINDOWS.iter().for_each(|id| desktop.close(*id));
        let ((w, h), [left, top, right, bottom]) = (what.size(), what.shown());
        let title = match what {
            What::Face { .. } => None,
            What::Hair { .. } => Some("GAME_HAIRTRYON_TITLE3"),
            What::Motion { .. } => Some("GAME_MOTIONTRY_TITLE"),
        };
        desktop.open(Window {
            id: what.window(),
            at: ((desktop.size.0 - w) / 2, (desktop.size.1 - h) / 2),
            size: (w, h),
            title: title.map(|key| texts.get(key).to_owned()),
            ..Default::default()
        });
        self.0 = Some(Open {
            what,
            figure: Figure::new((right - left, bottom - top), ZOOM),
            motion: 0,
            from,
        });
    }

    /// The server is told of the closed window in [`Self::update`].
    pub fn close(&self, desktop: &mut Desktop) {
        WINDOWS.iter().for_each(|id| desktop.close(*id));
    }

    pub fn figure(&mut self) -> Option<&mut Figure> {
        self.0.as_mut().map(|o| &mut o.figure)
    }

    /// Whether the mouse is over the figure.
    pub fn over(&self, desktop: &mut Desktop) -> bool {
        let Some(open) = &self.0 else { return false };
        let id = open.what.window();
        if desktop.under() != Some((id, None)) {
            return false;
        }
        let cursor = desktop.cursor;
        let at = desktop.window(id).map_or((0, 0), |w| w.at);
        crate::ui::inside(open.what.shown(), (cursor.0 - at.0, cursor.1 - at.1))
    }

    /// What a button does, or the text of a box.
    pub fn command(
        &mut self,
        (window, control): Command,
        own: u32,
        desktop: &mut Desktop,
        (texts, letters): (&Texts, &Text),
    ) -> Result<Option<Deed>, String> {
        let Some(open) = &mut self.0 else {
            return Ok(None);
        };
        let chosen = match &open.what {
            What::Face {
                item: Some(item),
                faces,
                at,
            } => faces.get(*at).map(|f| (*item, f[0])),
            _ => None,
        };
        if window == ASK {
            desktop.close(ASK);
            let (item, face) = match chosen.filter(|_| control == OK) {
                Some(chosen) => chosen,
                None => return Ok(None),
            };
            desktop.close(FACE);
            return Ok(Some(Deed::Send(face::change(item, face))));
        }
        match control {
            OK => match chosen {
                Some((_, face)) if face == own => {
                    return Err(texts.get("GAME_FACECHANGEVIEW_ERROR2_STRING").to_owned());
                }
                Some(_) => {
                    let message = texts.get("GAME_CAUTION_STRING");
                    let size = desktop.size;
                    desktop.open(question(ASK, message, letters, size));
                }
                None => {}
            },
            CANCEL => self.close(desktop),
            RESET => {
                open.motion = 0;
                if let What::Hair { at, .. } = &mut open.what {
                    *at = (0, 0);
                }
            }
            MOTION if window == MOTIONS_WINDOW => open.what.begin(),
            MOTION => open.motion = (open.motion + 1) % MOTIONS.len(),
            BACK..=0x72 => open.what.turn(control - BACK, false),
            NEXT..=0x82 => open.what.turn(control - NEXT, true),
            _ => {}
        }
        Ok(None)
    }

    /// The packet once the window for faces is gone, however it went.
    pub fn left(&mut self, desktop: &mut Desktop) -> Option<Deed> {
        let open = self.0.as_ref()?;
        let id = open.what.window();
        if open.from != INFO && desktop.window(open.from).is_none() {
            self.close(desktop);
        }
        if desktop.window(id).is_some() {
            return None;
        }
        desktop.close(ASK);
        self.0 = None;
        (id == FACE).then(|| Deed::Send(face::close()))
    }

    pub fn update(
        &mut self,
        dt: f32,
        control: bool,
        (look, bag, wearer): (&Character, &Bag, &Wearer),
        map: &Map,
        desktop: &mut Desktop,
        (tables, loader): (&Tables, &mut Loader),
    ) {
        let Some(open) = &mut self.0 else { return };
        let (what, figure) = (&mut open.what, &mut open.figure);
        let id = what.window();
        let held = match desktop.pressed() {
            Some((window, NEARER)) if window == id => -1.0,
            Some((window, FARTHER)) if window == id => 1.0,
            _ => 0.0,
        };
        let pitch = what.aim(look.race == 1).1;
        let limits = (pitch, LEAST.min(pitch), 0.5);
        figure
            .view
            .update(dt, held, desktop.cursor, control, limits);
        let mut worn = Vec::new();
        for item in bag
            .items
            .iter()
            .filter(|i| (WORN..PARTS).contains(&i.place))
        {
            if !what.bares(item.place) {
                worn.push((item.place, item.kind, item.look));
            }
        }
        let (outfit, _) = dress(worn, &[], wearer, tables);
        let mut look = look.clone();
        what.put_on(&mut look);
        figure.actor.set = tables.set(&look, &outfit);
        figure.actor.idle = Some(tables.act(figure.actor.set, MOTIONS[open.motion]));
        if let What::Motion {
            motions,
            at,
            begins,
        } = what
            && std::mem::take(begins)
            && let Some(m) = motions.get(*at)
        {
            let actor = &mut figure.actor;
            actor.perform(m.number, m.repeats, 10, false, tables, loader);
        }
        figure.update(
            dt,
            Body::Person(Box::new(look), outfit),
            map,
            tables,
            loader,
        );
    }

    pub fn draw(&mut self, titania: bool, renderer: &Renderer, painter: &mut Painter) {
        if let Some(open) = &mut self.0 {
            let (height, pitch) = open.what.aim(titania);
            let camera = (height, pitch, distance(open.figure.view.zoom));
            let canvas = &mut self.1[open.what.place()];
            open.figure.draw(camera, canvas, renderer, painter);
        }
    }

    pub fn prepare(&self, desktop: &mut Desktop, texts: &Texts, painter: &Painter) {
        let Some(open) = &self.0 else { return };
        let what = &open.what;
        let width = what.size().0;
        let Some(window) = desktop.window(what.window()) else {
            return;
        };
        let mut art: Vec<_> = open
            .figure
            .art(&self.1[what.place()], what.shown())
            .into_iter()
            .collect();
        // A note, which is empty in the sheet of this client.
        let note = match what {
            What::Face { .. } => (112, 352),
            What::Hair { .. } => (213, 333),
            What::Motion { .. } => (130, 363),
        };
        let note = Art::Sprite(Sprite(Sheet::World02, [91, 82, 125, 14]), note);
        art.extend([note, Art::Fill([1, 374, width - 1, 375], LINE)]);
        let arrow = |id, x, y, u| Control::button(id, [x, y, 16, 16], Sheet::Arrows, (u, 160));
        let mut controls = Vec::new();
        for (n, (tag, chosen, choice)) in (0..).zip(what.rows(texts)) {
            let y = i32::from(n);
            // Label, arrows, text: where they are and how wide.
            let (label, buttons, name) = match what {
                What::Face { .. } => (
                    [3, 417 + 23 * y, 64, 14],
                    (53, 233, 420 + 22 * y),
                    [75, 419 + 22 * y, 150, 18],
                ),
                What::Hair { .. } => (
                    [8, 417 + 20 * y, 81, 14],
                    (80, 310, 418 + 20 * y),
                    [100, 419 + 20 * y, 205, 14],
                ),
                What::Motion { .. } => ([8, 417, 81, 14], (90, 235, 418), [110, 419, 120, 14]),
            };
            let mut row = |place, line: &str, at| {
                art.push(text(painter, place, Font::Small, line, BROWN, at));
            };
            row(label, &tag, At::Left);
            row(name, &chosen, At::Middle);
            controls.push(arrow(BACK + n, buttons.0, buttons.2, 194).when(choice));
            controls.push(arrow(NEXT + n, buttons.1, buttons.2, 210).when(choice));
        }
        let zoom = |id, x, y, u| Control::button(id, [x, y, 21, 22], Sheet::Part06, (u, 51));
        let button = |id, x, y, u| Control::button(id, [x, y, 56, 16], Sheet::Buttons, (u, 0));
        let wide = |id, at, v| Control::button(id, at, Sheet::Wear, (0, v)).across();
        match what {
            What::Face { item, .. } => {
                controls.push(zoom(NEARER, 176, 368, 186));
                controls.push(zoom(FARTHER, 204, 368, 144));
                if item.is_some() {
                    controls.push(button(OK, 57, 495, 0));
                }
                let x = if item.is_some() { 147 } else { 102 };
                controls.push(button(CANCEL, x, 495, 56));
            }
            What::Hair { .. } => {
                controls.push(zoom(NEARER, 277, 350, 186));
                controls.push(zoom(FARTHER, 305, 350, 144));
                controls.push(wide(RESET, [16, 384, 56, 16], 131));
                controls.push(wide(MOTION, [12, 350, 64, 18], 183));
                controls.push(button(CANCEL, 140, 494, 56));
            }
            What::Motion { motions, at, .. } => {
                let repeats = motions.get(*at).is_some_and(|m| m.repeats);
                let line = texts.get(&format!("GAME_MOTIONTRY_LOOP{}", u8::from(repeats)));
                let place = [8, 436, 215, 44];
                art.push(text(painter, place, Font::Small, line, BROWN, At::Left));
                controls.push(zoom(NEARER, 197, 380, 186));
                controls.push(zoom(FARTHER, 225, 380, 144));
                controls.push(wide(RESET, [16, 389, 56, 16], 131));
                controls.push(wide(MOTION, [12, 365, 64, 18], 183));
                controls.push(button(CANCEL, 100, 494, 56));
            }
        }
        window.art = art;
        window.refill(controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn faces_go_by_kind_and_colour() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        // Several kinds, each in fifteen colours.
        let faces = texts.faces_of(16_017_307);
        assert_eq!(faces.len(), 180);
        assert_eq!(turn(&faces, 0, true, true), 1);
        assert_eq!(turn(&faces, 0, true, false), 14);
        assert_eq!(turn(&faces, 3, false, true), 15);
        assert_eq!(turn(&faces, 15, false, false), 0);
        assert_eq!(turn(&faces, 0, false, false), 165);
        // The old ones go one by one.
        let faces = texts.faces_of(16_017_500);
        assert!(old(&faces));
        assert_eq!(turn(&faces, 0, false, false), faces.len() - 1);
        // One without any other stays.
        assert_eq!(turn(&[[2056, 259, 0]], 0, false, true), 0);
    }

    #[test]
    fn a_face_is_changed_after_a_question() {
        let (mut desktop, letters) = (Desktop::default(), Text::open(14).unwrap());
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let mut tryon = Tryon::default();
        tryon.change(9, 16_017_307, &mut desktop, &texts);
        let about = (&texts, &letters);
        // The own face is refused.
        let own = tryon.command((FACE, OK), 2056, &mut desktop, about);
        assert!(own.is_err());
        for command in [(FACE, NEXT + 1), (FACE, OK)] {
            assert!(matches!(
                tryon.command(command, 2056, &mut desktop, about),
                Ok(None)
            ));
        }
        let Ok(Some(Deed::Send(packet))) = tryon.command((ASK, OK), 2056, &mut desktop, about)
        else {
            panic!("nothing was sent")
        };
        assert_eq!(packet, face::change(9, 2057));
        assert!(desktop.window(FACE).is_none());
        let Some(Deed::Send(packet)) = tryon.left(&mut desktop) else {
            panic!("the server does not know")
        };
        assert_eq!(packet, face::close());
        assert!(tryon.left(&mut desktop).is_none());
    }

    #[test]
    fn hair_goes_by_group() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let (mut desktop, mut tryon) = (Desktop::default(), Tryon::default());
        // For women only, in two styles.
        let item = (10_020_750, "A letter");
        assert!(texts.has_hair(item.0) && texts.hair_of(item.0, 0).next().is_none());
        assert!(tryon.try_on(item, INFO, 1, &mut desktop, &texts));
        let open = tryon.0.as_mut().unwrap();
        let mut look = Character::default();
        open.what.put_on(&mut look);
        assert_eq!((look.hair_style, look.wig), (5, 19));
        open.what.turn(1, false);
        open.what.put_on(&mut look);
        assert_eq!((look.hair_style, look.wig), (5, 8));
        assert_eq!(open.what.rows(&texts)[2].1, "Twintail");
        // Who has none of it keeps the own hair.
        assert!(tryon.try_on(item, INFO, 0, &mut desktop, &texts));
        let what = &mut tryon.0.as_mut().unwrap().what;
        what.turn(2, true);
        what.put_on(&mut look);
        assert_eq!((look.wig, &*what.rows(&texts)[0].1), (8, "-"));
        assert!(!tryon.try_on((1, ""), INFO, 0, &mut desktop, &texts));
    }

    #[test]
    fn motions_go_round() {
        let texts = Texts::open(Path::new("../../data")).unwrap();
        let (mut desktop, mut tryon) = (Desktop::default(), Tryon::default());
        assert!(tryon.try_on((16_017_000, ""), 0xD48, 0, &mut desktop, &texts));
        let what = &mut tryon.0.as_mut().unwrap().what;
        let What::Motion { motions, .. } = &*what else {
            panic!("no motions")
        };
        assert_eq!((motions.len(), motions[0].number), (14, 2000));
        assert!(!motions[0].repeats && motions[1].repeats);
        assert_eq!(what.rows(&texts)[0].1, "Ultra Surprised");
        what.turn(0, false);
        assert_eq!(what.rows(&texts)[0].1, "Refuses");
        // It goes with the shop that it was opened from, and the server hears nothing.
        assert!(tryon.left(&mut desktop).is_none() && tryon.0.is_none());
    }
}
