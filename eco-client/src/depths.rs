//! Maps that are put together from pieces: dungeons and captures. Their pieces on the small map and on the large one, and
//! the pictures of all small maps.
//!
//! From eco.exe: a piece `0x8aad50` and `0x8a78e0`, who is in it `0x90e710`, dungeons `0x789590`, `0x7889e0`, `0x7893b0` and
//! `0x788ae0`, captures `0x787d60`, `0x787ad0`, `0x78be70` and `0x8aa730`, tips `0x78e210`, files of the pictures `0x791690`,
//! `0x7912d0` and `0x8a7590`.

use crate::actor::Loader;
use crate::gallery::Picture;
use crate::look::{cell, number};
use crate::ui::{Art, CLOSE, Control, Desktop, Kind, LOCK, Painter, Sheet, Sprite};
use crate::world_map::{Here, WORLD};
use crate::{goals, scene};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_assets::tex::Texture;
use eco_render::ui::TextureId;
use std::collections::{BTreeMap, HashMap};
use std::io::Result;
use std::path::Path;

/// Pieces of a dungeon from one side to the other.
const DUNGEON: u8 = 20;
/// Side of a piece in its picture.
const PIECE: i32 = 48;
/// The arrow of the player.
const ARROW: Sprite = Sprite(Sheet::Frames, [0, 149, 26, 26]);
/// The room with the reward is in the middle.
const MIDDLE: u8 = 12;

/// Files for the small map of `id`, of which the first that there is counts. `column`: a number of a row in `mapname.csv`, or 0.
pub fn pictures(id: u32, column: impl Fn(u32, usize) -> u32) -> Vec<String> {
    let whole = |id: u32| id / 1000 * 1000;
    let used = |id: u32| match column(whole(id), 7) {
        other if id / 10_000_000 == 5 && other > 0 => other,
        _ => id,
    };
    let files = |id: u32| {
        let (n, k) = (id / 1000 % 1000, id / 1_000_000 % 10);
        let letters = match id / 10_000_000 {
            1 | 3 => "m",
            2 => "d",
            10 if k == 0 => "md",
            11 if k == 0 => "pp",
            8 | 12 => return vec![format!("{}.bmp", whole(id))],
            _ => return Vec::new(),
        };
        let own = format!("{letters}{n:03}.bmp");
        match (letters.len(), k) {
            (2, _) => {
                let base = column(whole(id), 5);
                let n = if base > 0 { base / 1000 % 1000 } else { n };
                vec![format!("{letters}{n:03}.bmp")]
            }
            (_, 0) => vec![own],
            _ => vec![format!("{letters}{n:03}_{k:02}.bmp"), own],
        }
    };
    let mut all = files(used(id));
    if matches!(id / 10_000_000, 8 | 12) {
        all.extend(files(used(column(whole(id), 5))));
    }
    all
}

/// The tables.
#[derive(Default)]
pub struct Book {
    /// `it_maptype.csv`: files of the picture for each way the piece can be turned.
    pieces: HashMap<u32, [String; 4]>,
    /// Columns 4, 5 and 7 of `mapname.csv`: whether there is a small map, and whose pictures it has.
    maps: HashMap<u32, [u32; 3]>,
    pub goals: goals::Book,
    pub scenes: scene::Book,
}

impl Book {
    pub fn open(data: &Path) -> Result<Self> {
        let mut archive = Archive::open(&data.join("xls/table"))?;
        let mut table = |name: &str| {
            let bytes = archive.read(name)?.unwrap_or_default();
            Ok::<_, std::io::Error>(parse_table(&bytes))
        };
        let pieces = table("it_maptype.csv")?.into_iter();
        let maps = table("mapname.csv")?.into_iter();
        Ok(Self {
            pieces: pieces
                .map(|r| {
                    let file = |i| cell(&r, 2 + i).to_owned();
                    (number(&r, 0), std::array::from_fn(file))
                })
                .collect(),
            maps: maps
                .map(|r| (number(&r, 0), [4, 5, 7].map(|i| number(&r, i))))
                .collect(),
            goals: goals::Book::open(&mut table)?,
            scenes: scene::Book::open(&mut table)?,
        })
    }

    /// Whether a map with pieces has a small map (`0x78b990`).
    pub fn drawn(&self, map: u32) -> bool {
        let row = self.maps.get(&(map / 1000 * 1000));
        row.is_some_and(|row| row[0] != 0)
    }

    fn piece(&self, map: u32, turned: u8) -> Vec<String> {
        let files = self.pieces.get(&(map / 1000 * 1000));
        let file = files.and_then(|files| files.get(usize::from(turned / 2)));
        file.into_iter().cloned().collect()
    }

    /// Unlike the small map this one takes the picture of the other map first.
    fn room(&self, map: u32) -> Vec<String> {
        let column = |id: u32, i: usize| {
            let row = self.maps.get(&id);
            row.map_or(0, |row| if i == 5 { row[1] } else { row[2] })
        };
        let other = column(map / 1000 * 1000, 5);
        let mut files = pictures(if other > 0 { other } else { map }, column);
        files.push("unknown.bmp".to_owned());
        files
    }
}

/// Which kind of these a map is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deep {
    Dungeon,
    Capture,
}

pub fn deep(map: u32) -> Option<Deep> {
    match map / 10_000_000 {
        6 => Some(Deep::Dungeon),
        8 => Some(Deep::Capture),
        _ => None,
    }
}

/// Whether the large map of a capture can open, by the size of the small one (`0x787520`).
pub fn is_room((width, height): (i32, i32)) -> bool {
    [width, height].iter().any(|side| matches!(side, 64 | 128))
}

struct Piece {
    map: u32,
    files: Vec<String>,
}

/// One for the small map.
pub struct Near {
    picture: Option<TextureId>,
    /// How many pieces it is away from the player.
    away: (i32, i32),
    /// Who of the party is there.
    names: Vec<String>,
}

type Loaded = (TextureId, (i32, i32));
/// By their files. None while it is on its way, and where there is none.
type Pictures = HashMap<Vec<String>, Option<Loaded>>;

/// Asks for it the first time.
fn picture(pictures: &mut Pictures, files: &[String], loader: &Loader) -> Option<Loaded> {
    if let Some(known) = pictures.get(files) {
        return *known;
    }
    pictures.insert(files.to_vec(), None);
    if !files.is_empty() {
        loader.picture(Picture::Map(files.to_vec()));
    }
    None
}

#[derive(Default)]
pub struct Depths {
    dungeon: BTreeMap<(u8, u8), Piece>,
    /// Of a capture, row by row.
    rooms: BTreeMap<u8, Piece>,
    /// Where the player is.
    here: Option<(u8, u8)>,
    page: u8,
    /// Where the others of the party are.
    members: HashMap<u32, (u8, u8)>,
    /// Which way is up in the dungeon, in degrees.
    north: i32,
    pictures: Pictures,
    fresh: Vec<(Vec<String>, Texture)>,
}

/// `0x911850`
pub fn north(turned: u8) -> i32 {
    i32::from((turned.wrapping_add(4)) & 7) * 45
}

impl Depths {
    /// To another map, which is a piece of a dungeon if it is on a grid.
    pub fn enter(&mut self, map: u32, grid: Option<(u8, u8)>, turned: u8, book: &Book) {
        self.north = north(turned);
        self.here = grid;
        match grid {
            Some(grid) => self.see(map, grid, turned, book),
            None => self.dungeon.clear(),
        }
    }

    pub fn see(&mut self, map: u32, grid: (u8, u8), turned: u8, book: &Book) {
        if grid.0 < DUNGEON && grid.1 < DUNGEON {
            let files = book.piece(map, turned);
            self.dungeon.insert(grid, Piece { map, files });
        }
    }

    pub fn member(&mut self, person: u32, grid: (u8, u8)) {
        self.members.insert(person, grid);
    }

    pub fn forget(&mut self) {
        self.dungeon.clear();
    }

    /// `page` counts from 1.
    pub fn room(&mut self, page: u8, map: u32, book: &Book) {
        if let Some(page @ ..25) = page.checked_sub(1) {
            self.page = page;
            let files = book.room(map);
            self.rooms.insert(page, Piece { map, files });
        }
    }

    /// The way to the reward is open: only its room is left.
    pub fn reward(&mut self, map: u32, book: &Book) {
        self.rooms.clear();
        self.room(MIDDLE + 1, map, book);
    }

    pub fn north(&self) -> i32 {
        self.north
    }

    pub fn no_rooms(&mut self) {
        self.rooms.clear();
    }

    pub fn loaded(&mut self, which: &Picture, picture: &mut Option<Texture>) {
        if let Picture::Map(files) = which {
            self.fresh
                .extend(picture.take().map(|p| (files.clone(), p)));
        }
    }

    /// What the small map shows of a dungeon. `party`: number, name and map.
    pub fn near(&mut self, party: &[(u32, String, u32)], loader: &Loader) -> Vec<Near> {
        let Some((x, y)) = self.here else {
            return Vec::new();
        };
        let mut near = Vec::new();
        for (grid, piece) in &self.dungeon {
            let there = |id: &u32| self.members.get(id) == Some(grid);
            let names = party
                .iter()
                .filter(|(id, _, map)| *map == piece.map && there(id));
            near.push(Near {
                names: names.map(|(_, name, _)| name.clone()).collect(),
                picture: picture(&mut self.pictures, &piece.files, loader).map(|p| p.0),
                away: (
                    i32::from(grid.0) - i32::from(x),
                    i32::from(grid.1) - i32::from(y),
                ),
            });
        }
        near
    }

    /// New pictures go to the graphics card.
    pub fn upload(&mut self, painter: &mut Painter) {
        for (files, picture) in self.fresh.drain(..) {
            let size = (picture.width as i32, picture.height as i32);
            let id = painter.ui.add_smooth(&picture);
            self.pictures.insert(files, Some((id, size)));
        }
    }

    /// Fills the window of the large map, which is open.
    pub fn draw_world(
        &mut self,
        kind: Deep,
        near: &[Near],
        here: &Here,
        desktop: &mut Desktop,
        loader: &Loader,
    ) {
        let Some(window) = desktop.window(WORLD) else {
            return;
        };
        window.controls.retain(|c| matches!(c.id, CLOSE | LOCK));
        window.art = vec![Art::Fill([5, 16, 525, 556], 0xFF00_0000)];
        let turn = (here.degrees - self.north) as f32;
        let mut arrow = |at| window.art.push(Art::Turned(ARROW, at, turn.to_radians()));
        match kind {
            Deep::Dungeon => {
                let Some((x, y)) = self.here else { return };
                let corner = |(gx, gy): (i32, i32)| (26 * gx + 5, 28 * gy + 16);
                let own = (i32::from(x), i32::from(y));
                arrow(corner(own));
                let pieces = near.iter().map(|one| {
                    let (left, top) = corner((own.0 + one.away.0, own.1 + one.away.1));
                    let to = [left, top, left + 26, top + 28];
                    one.art(to, [0, 0, PIECE, PIECE], 0x8000_00FF)
                });
                window.art.splice(1..1, pieces);
            }
            Deep::Capture => {
                let place = |page: u8| {
                    let (x, y) = (i32::from(page % 5), i32::from(page / 5));
                    (96 * x + 25, 96 * y + 36)
                };
                let mut small = false;
                let mut art = Vec::new();
                for (&page, room) in &self.rooms {
                    let (x, y) = place(page);
                    let to = [x, y, x + 96, y + 96];
                    art.push(match picture(&mut self.pictures, &room.files, loader) {
                        Some((id, size)) if is_room(size) => {
                            small |= page == self.page && size.0 == 64;
                            Art::Picture(id, to, [0, 0, size.0, size.1], u32::MAX)
                        }
                        // Larger ones are left out.
                        Some(_) => continue,
                        None => Art::Fill(to, 0x8000_00FF),
                    });
                }
                let (x, y) = place(self.page);
                // The picture of a small room has an edge around it.
                let along =
                    |cell: i32| ((cell + 1 + if small { 32 } else { 0 }) as f32 * 0.75) as i32;
                arrow((x - 13 + along(here.cell.0), y - 13 + along(here.cell.1)));
                window.art.splice(1..1, art);
            }
        }
    }
}

impl Near {
    /// `none`: its colour without a picture.
    fn art(&self, to: [i32; 4], from: [i32; 4], none: u32) -> Art {
        match (self.picture, self.names.is_empty()) {
            (Some(id), true) => Art::Picture(id, to, from, u32::MAX),
            (Some(id), false) => Art::Picture(id, to, from, 0xFFFF_8080),
            (None, true) => Art::Fill(to, none),
            (None, false) => Art::Fill(to, 0xFF80_80FF),
        }
    }
}

/// The small map of a dungeon with sides this long: its pictures, and the names over them.
pub fn small(near: &[Near], side: i32, turn: f32) -> (Vec<Art>, Vec<Control>) {
    let (mut art, mut tips) = (Vec::new(), Vec::new());
    for one in near {
        let along = |away: i32| {
            let from = side / 2 - PIECE / 2 + PIECE * away;
            (from.max(0), (from + PIECE).min(side), from)
        };
        let ((left, right, x), (top, bottom, y)) = (along(one.away.0), along(one.away.1));
        if left >= right || top >= bottom {
            continue;
        }
        let to = [left + 5, top + 16, right + 5, bottom + 16];
        art.push(one.art(to, [left - x, top - y, right - x, bottom - y], 0xFF00_00FF));
        if !one.names.is_empty() {
            tips.push(Control {
                id: 0,
                rect: to,
                kind: Kind::Tip(one.names.join("\n")),
            });
        }
    }
    let middle = |from| from + (side - 26) / 2;
    art.push(Art::Turned(ARROW, (middle(5), middle(16)), turn));
    (art, tips)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_maps_have_their_pictures() {
        let data = Path::new("../../data");
        let book = Book::open(data).unwrap();
        let mut archive = Archive::open(&data.join("sprite/minimap/minimap")).unwrap();
        let mut first = |id: u32| {
            let column = |id: u32, i: usize| {
                let row = book.maps.get(&id);
                row.map_or(0, |row| if i == 5 { row[1] } else { row[2] })
            };
            let mut files = pictures(id, column).into_iter();
            files.find(|file| archive.read(file).unwrap().is_some())
        };
        // As in the client's own files: `0x791690` with every row that shows another map.
        for (id, file) in [
            (10_023_000, "m023.bmp"),
            (11_023_000, "m023_01.bmp"),
            (12_060_000, "m060.bmp"),
            (20_000_000, "d000.bmp"),
            (22_198_000, "d198_02.bmp"),
            (80_000_001, "80000000.bmp"),
            (80_020_003, "m059.bmp"),
            (80_030_000, "d164.bmp"),
            (80_060_000, "80010000.bmp"),
            (120_000_005, "120000000.bmp"),
            (120_001_000, "m070.bmp"),
            (120_006_000, "d198_02.bmp"),
            (120_026_000, "m032.bmp"),
        ] {
            assert_eq!(first(id).as_deref(), Some(file), "{id}");
        }
        assert_eq!(first(60_000_000), None);
        assert_eq!(first(120_033_000), None);
        assert_eq!(first(70_000_000), None);
    }

    #[test]
    fn a_dungeon_is_seen_piece_by_piece() {
        let book = Book::open(Path::new("../../data")).unwrap();
        assert!(book.drawn(60_002_001) && !book.drawn(60_906_000));
        assert_eq!(book.piece(64_014_003, 4), ["64014000_n.bmp"]);
        assert_eq!(book.piece(64_014_003, 9), [""; 0]);
        let mut depths = Depths::default();
        depths.enter(60_002_001, Some((10, 10)), 4, &book);
        depths.enter(64_014_001, Some((10, 11)), 6, &book);
        assert_eq!((depths.north, depths.dungeon.len()), (90, 2));
        // Out of the grid there is no piece.
        depths.see(64_014_001, (20, 0), 0, &book);
        assert_eq!(depths.dungeon.len(), 2);
        depths.enter(10_023_000, None, 4, &book);
        assert_eq!((depths.north, depths.dungeon.len()), (0, 0));
    }

    #[test]
    fn pieces_are_cut_at_the_edge() {
        let near = |away| Near {
            picture: None,
            away,
            names: vec!["Belial".into()],
        };
        let all = [near((0, 0)), near((1, 0)), near((2, 0))];
        let (art, tips) = small(&all, 128, 0.0);
        // The third one is out of sight.
        assert_eq!((art.len(), tips.len()), (3, 2));
        assert_eq!(tips[0].rect, [45, 56, 93, 104]);
        assert_eq!(tips[1].rect, [93, 56, 133, 104]);
    }

    #[test]
    fn the_large_map_is_for_small_rooms() {
        assert!(is_room((64, 64)) && is_room((128, 128)) && !is_room((256, 256)));
        let book = Book::open(Path::new("../../data")).unwrap();
        assert_eq!(book.room(80_010_000), ["80010000.bmp", "unknown.bmp"]);
        assert_eq!(book.room(80_020_000), ["m059.bmp", "unknown.bmp"]);
        let mut depths = Depths::default();
        depths.room(0, 1, &book);
        depths.room(26, 1, &book);
        assert!(depths.rooms.is_empty());
    }
}
