//! Puts characters and other models together from the game archives and moves them.
//!
//! From eco.exe: default part names `0x8fb250`, body merge `0x8ff070`, sockets `0x9304e0` (part slot N goes to socket
//! `sNN`) and `0x52fd00` (their transform), animation names of parts `0x8ff680`, starting a clip `0x50a000`, looping
//! and the end of a fade `0x50a420`.

use crate::loading::random;
use crate::look::{self, Motions, Parts, Tables};
use crate::net::invalid;
use crate::online::Dressed;
use crate::select::EMPTY_MOTIONS;
use eco_assets::anim::{Clip, parse_clip};
use eco_assets::archive::Archive;
use eco_assets::attr::{Material, parse_attr};
use eco_assets::mrb::{HitBox, Mesh, Model, Name, Skeleton, parse_model};
use eco_assets::tex::{Texture, parse_texture};
use eco_protocol::login;
use eco_protocol::map::Outfit;
use eco_render::material::{Context, parse_context};
use eco_render::pose::Pose;
use eco_render::{Cover, Drawable, Renderer};
use glam::{Mat4, Quat, Vec3};
use std::io::Result;
use std::path::Path;
use std::rc::Rc;

pub struct Piece {
    /// See [`Renderer::upload`]: the base of its part plus its place in the model file (`0x938230`).
    pub order: u32,
    pub mesh: Mesh,
    texture: Texture,
    /// For a material that mixes two.
    second: Option<Texture>,
    /// How the picture moves over the mesh, empty if it does not.
    pub movement: Name,
    pub material: Material,
    context: Context,
    /// Of the model it belongs to (`0x940390`), 0 for none.
    pub effect: u16,
    /// Its picture may have smaller copies for afar.
    pub mips: bool,
}

impl Piece {
    /// `room`: how many copies there can be.
    pub fn upload(&self, renderer: &Renderer, room: usize) -> Drawable {
        let cover = Cover {
            texture: &self.texture,
            second: self.second.as_ref(),
            material: &self.material,
            context: &self.context,
            mips: self.mips && renderer.mips,
        };
        renderer.upload(self.order, &self.mesh, &cover, room)
    }
}

/// What an attr entry names: a model and its visible meshes.
pub struct Loaded {
    pub skeleton: Skeleton,
    pub boxes: Vec<HitBox>,
    pub pieces: Vec<Piece>,
    /// The file of the model, which may also hold a clip.
    pub file: Vec<u8>,
}

/// A model with its own skeleton and animation.
struct Part {
    /// Where on the body it hangs; None for the body itself.
    socket: Option<String>,
    skeleton: Skeleton,
    pieces: Vec<Piece>,
    /// By motion.
    clips: Vec<(&'static str, Clip)>,
    /// Index into `clips`.
    playing: Option<usize>,
    /// Leads to the start of the playing clip, and is played before it.
    fade: Option<Clip>,
    /// Milliseconds into the fade or else the clip.
    time: f32,
    scale: f32,
}

/// A player character, or any other model.
pub struct Character {
    /// The body comes first.
    parts: Vec<Part>,
    /// The body's own; see [`HitBox`].
    pub boxes: Vec<HitBox>,
    motion: &'static str,
    /// Stops at the end of the motion instead of starting over.
    once: bool,
    /// Hands without a weapon, by motion.
    hidden: Vec<(&'static str, &'static [&'static str])>,
    /// Those of the current motion, or of the last one that this figure was loaded with.
    bare: &'static [&'static str],
    /// The effects that the last step has started, None where it stops them.
    pub shown: Vec<Option<u32>>,
    /// The clip came to where it hits, in the last step.
    pub struck: bool,
    /// And how often it came to a mark for what a weapon shows.
    pub flung: usize,
}

/// Draw order of the parts by slot, `0xb7d970`. The body has 100, the pieces added to it 0.
const PART_ORDER: [u32; 27] = [
    100, 200, 400, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 100, 300,
    300, 300, 300, 200, 200, 200, 200, 200,
];
const BODY_ORDER: u32 = 100;

/// The archives that hold models.
pub struct Archives {
    attr: Vec<Archive>,
    mrb: Vec<Archive>,
    tex: Vec<Archive>,
    anim: Vec<Archive>,
    ct: Vec<Archive>,
}

/// Folders with characters, their equipment, or what rooms are made of. The client puts the files of all of them in one map (`0x936d80`), where a
/// later folder replaces a name of an earlier one.
const FOLDERS: [&str; 22] = [
    "map",
    "mapobj",
    "chara",
    "chara2",
    "chara3",
    "chara4",
    "chara5",
    "chara6",
    "chara7",
    "chara8",
    "chara9",
    "chara10",
    "face",
    "face2",
    "face3",
    "effect",
    "monster",
    "monster2",
    "npc",
    "marionette",
    "other",
    "furniture",
];

impl Archives {
    pub fn open(data: &Path) -> Result<Self> {
        let open = |kind| {
            // The first hit counts in `find`, so the last folder comes first.
            let paths = FOLDERS.iter().rev().map(|f| data.join(f).join(kind));
            // Not every folder has every kind.
            let there = paths.filter(|p| p.with_extension("hed").exists());
            there.map(|p| Archive::open(&p)).collect::<Result<Vec<_>>>()
        };
        Ok(Self {
            attr: open("attr")?,
            mrb: open("mrb")?,
            tex: open("tex")?,
            anim: open("anim")?,
            ct: open("ct")?,
        })
    }

    pub fn load(&mut self, attr: &str, order: u32) -> Result<Loaded> {
        let materials = need(&mut self.attr, attr.as_bytes())?;
        let attr = parse_attr(&materials).ok_or_else(|| invalid(format!("{attr}: rusak")))?;
        let model = need(&mut self.mrb, &attr.model)?;
        let Model {
            skeleton,
            meshes,
            boxes,
        } = parse_model(&model).ok_or_else(|| invalid("model rusak"))?;
        let mut materials = attr.materials;
        if attr.effect == 0 {
            materials.iter_mut().for_each(|m| m.movement.clear());
        }
        let mut pieces = Vec::new();
        for (order, mesh) in (order..).zip(meshes) {
            let Some(i) = materials.iter().position(|m| m.node == mesh.name) else {
                continue;
            };
            // Several meshes can have the same one.
            let material = materials[i].clone();
            if !material.visible {
                continue;
            }
            let before = pieces.last().map(|p: &Piece| &p.texture);
            match self.piece(order, mesh, material, before) {
                Ok(piece) => pieces.push(Piece {
                    effect: attr.effect,
                    ..piece
                }),
                Err(e) => eprintln!("Sebagian model tidak digambar: {e}"),
            }
        }
        Ok(Loaded {
            skeleton,
            boxes,
            pieces,
            file: model,
        })
    }

    /// `before`: the picture of the mesh before this one. The client leaves the last one in place if there is none
    /// (`0x51d570`); it is not always of the same model there.
    fn piece(
        &mut self,
        order: u32,
        mesh: Mesh,
        mut material: Material,
        before: Option<&Texture>,
    ) -> Result<Piece> {
        let texture = match find(&mut self.tex, &material.textures[0])? {
            Some(bytes) => parse_texture(&bytes).ok_or_else(|| invalid("tekstur rusak"))?,
            None => before.cloned().unwrap_or_else(|| Texture {
                width: 1,
                height: 1,
                bgra: vec![255; 4],
            }),
        };
        let context = match material.context.as_slice() {
            b"" if mesh.palette.is_empty() => b"RIGID_TOON.CT",
            b"" => b"BLEND_TOON.CT",
            name => name,
        };
        let bytes = need(&mut self.ct, context)?;
        let name = String::from_utf8_lossy(context);
        let context = parse_context(&bytes)
            .ok_or_else(|| invalid(format!("material {name} belum didukung")))?;
        let second = context.mixes().then(|| {
            let second = need(&mut self.tex, &material.textures[1])?;
            parse_texture(&second).ok_or_else(|| invalid("tekstur kedua rusak"))
        });
        Ok(Piece {
            order,
            mesh,
            texture,
            second: second.transpose()?,
            movement: std::mem::take(&mut material.movement),
            material,
            context,
            effect: 0,
            mips: false,
        })
    }

    /// The first of `names` that loads.
    fn first(&mut self, names: &[String], order: u32) -> Result<Loaded> {
        let mut result = Err(invalid("tidak ada nama model"));
        for name in names {
            result = self.load(name, order);
            if result.is_ok() {
                break;
            }
        }
        result
    }

    /// Meshes of a body piece that the bones of `body` can move. If one does not fit, the client also adds what fits
    /// from the next name (`0x8f8ef0`).
    fn body_piece(&mut self, names: &[String], body: &Skeleton) -> Result<Vec<Piece>> {
        let fits = |piece: &Piece| {
            let has = |bone: &Name| body.bones.iter().any(|b| !b.socket && b.name == *bone);
            piece.mesh.palette.iter().all(has)
        };
        let mut fitting = Vec::new();
        let mut error = invalid("tidak ada nama model");
        for name in names {
            match self.load(name, 0) {
                Ok(Loaded { pieces, .. }) => {
                    let count = pieces.len();
                    let before = fitting.len();
                    fitting.extend(pieces.into_iter().filter(fits));
                    if fitting.len() - before == count {
                        return Ok(fitting);
                    }
                    error = invalid(format!("{name}: tulangnya tidak ada di badan"));
                }
                Err(e) => error = e,
            }
        }
        match fitting.is_empty() {
            true => Err(error),
            false => Ok(fitting),
        }
    }

    /// The first of `names` that can be read. Hair and most equipment have none.
    fn clip(&mut self, names: &[String]) -> Option<Clip> {
        names.iter().find_map(|name| {
            let bytes = find(&mut self.anim, format!("{name}.MRB").as_bytes());
            let bytes = bytes.inspect_err(|e| eprintln!("Animasi {name} dilewati: {e}"));
            parse_clip(&bytes.ok()??)
        })
    }
}

fn find(archives: &mut [Archive], name: &[u8]) -> Result<Option<Vec<u8>>> {
    for a in archives {
        if let Some(bytes) = a.read(name)? {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

pub fn need(archives: &mut [Archive], name: &[u8]) -> Result<Vec<u8>> {
    let missing = || {
        let name = String::from_utf8_lossy(name);
        invalid(format!("{name} tidak ada di arsip"))
    };
    find(archives, name)?.ok_or_else(missing)
}

impl Part {
    fn new(
        skeleton: Skeleton,
        pieces: Vec<Piece>,
        motions: &[&'static str],
        mut clip: impl FnMut(&'static str) -> Option<Clip>,
    ) -> Self {
        let clips = motions.iter().filter_map(|m| Some((*m, clip(m)?)));
        Self {
            socket: None,
            skeleton,
            pieces,
            clips: clips.collect(),
            playing: None,
            fade: None,
            time: 0.0,
            scale: 1.0,
        }
    }

    /// The clip that moves the part now, and the time in it.
    fn clip(&self) -> Option<(&Clip, f32)> {
        let clip = self.fade.as_ref().or(Some(&self.clips[self.playing?].1));
        clip.map(|c| (c, self.time))
    }

    /// Without a clip for `motion` the part goes on as before.
    fn play(&mut self, motion: &str, fade: f32) {
        let Some(next) = self.clips.iter().position(|(m, _)| *m == motion) else {
            return;
        };
        self.fade = self
            .clip()
            .and_then(|(clip, time)| clip.fade(time, &self.clips[next].1, fade));
        self.playing = Some(next);
        self.time = 0.0;
    }

    /// `events` gets what happens on the way. Nothing does during a fade (`0x50a420`).
    fn advance(&mut self, dt: f32, once: bool, events: &mut Vec<Name>) {
        if let Some(fade) = &self.fade {
            self.time += dt * 1000.0;
            // What is left of `dt` is lost.
            if self.time > fade.end() {
                self.fade = None;
                self.time = 0.0;
            }
        } else if let Some((clip, time)) = self.clip() {
            let mut pass = |from, to| {
                let passed = clip.events.iter().filter(|(at, _)| (from..to).contains(at));
                events.extend(passed.map(|(_, text)| text.clone()));
            };
            let (next, end) = (time + dt * 1000.0, clip.end());
            pass(time, next);
            let after = match once {
                true => next.min(end),
                false => advance(time, dt, end),
            };
            if after < time {
                pass(0.0, after);
            }
            self.time = after;
        }
    }
}

/// Whether the line from `eye` along `direction` enters one of the boxes of a model at `root`.
pub fn crosses(boxes: &[HitBox], root: Mat4, eye: Vec3, direction: Vec3) -> bool {
    let inside = root.inverse();
    let (eye, direction) = (
        inside.transform_point3(eye),
        inside.transform_vector3(direction),
    );
    boxes.iter().any(|b| {
        let along = |v: Vec3| Vec3::from(b.axes.map(|axis| v.dot(axis.into())));
        let (from, way) = (along(eye - Vec3::from(b.center)), along(direction));
        let half = Vec3::from(b.size) / 2.0;
        let (a, b) = ((-half - from) / way, (half - from) / way);
        let (enter, leave) = (a.min(b).max_element(), a.max(b).min_element());
        enter >= 0.0 && enter <= leave
    })
}

/// Whether an event of a clip is a hit; one text can hold several (`0x900210`).
fn hits(event: &[u8]) -> bool {
    count(event, b"HIT") > 0
}

fn count(event: &[u8], command: &[u8]) -> usize {
    let commands = event.split(|&c| c == b',');
    commands.filter(|c| c.trim_ascii() == command).count()
}

/// Time after `dt` seconds in a looping clip that ends at `end`.
fn advance(time: f32, dt: f32, end: f32) -> f32 {
    wrap(time + dt * 1000.0, end)
}

/// The effects that an event of a clip starts, None where it stops them (`0x900210`). One EFF can name several.
fn shown(event: &str) -> Vec<Option<u32>> {
    let commands = event.split(',').map(str::trim);
    let deeds = commands.flat_map(|c| match c.strip_prefix("EFF ") {
        Some(numbers) => {
            let numbers = numbers.split_whitespace();
            numbers.filter_map(|n| n.parse().ok().map(Some)).collect()
        }
        None if c == "DELEFF" => vec![None],
        None => Vec::new(),
    });
    deeds.collect()
}

/// Whether an effect of a model is to be seen. These two only move pictures, see [`crate::scenery::movement`].
pub fn shows(effect: u32) -> bool {
    !matches!(effect, 0 | 9301 | 9302)
}

/// Starts over at `end`.
pub fn wrap(time: f32, end: f32) -> f32 {
    if time > end && end > 0.0 {
        time - (time / end).trunc() * end
    } else {
        time
    }
}

/// What a screen before the map is made of. Who has no motions is the figure of an empty slot.
pub struct Cast {
    pub room: Option<Character>,
    pub figures: Vec<Result<(Character, Option<Motions>)>>,
}

/// Everything from the game's data folder that characters are made of.
pub struct Wardrobe {
    pub archives: Archives,
    pub tables: Rc<Tables>,
}

impl Wardrobe {
    pub fn open(data: &Path) -> Result<Self> {
        Ok(Self {
            archives: Archives::open(data)?,
            tables: Rc::new(Tables::open(data)?),
        })
    }

    /// The ornament along the top and bottom of the select screen (`0x671160`).
    pub fn strip(&mut self) -> Result<Texture> {
        let strip = need(&mut self.archives.tex, b"cs_outline.tga")?;
        parse_texture(&strip).ok_or_else(|| invalid("cs_outline.tga: rusak"))
    }

    /// Brightness ramp that all toon materials share.
    pub fn ramp(&mut self) -> Result<Texture> {
        let ramp = need(&mut self.archives.tex, b"toon.bmp")?;
        parse_texture(&ramp).ok_or_else(|| invalid("toon.bmp: rusak"))
    }

    /// The round shadow (`0x8a3280`).
    pub fn spot(&mut self) -> Result<Texture> {
        let spot = need(&mut self.archives.tex, b"shadow.tga")?;
        parse_texture(&spot).ok_or_else(|| invalid("shadow.tga: rusak"))
    }

    /// `worn` are item ids in the order of packet 0x0029. Fails only without a body: other parts that cannot be loaded
    /// are left out, as in the client. Also gives the motions of the select screen, the only ones that are loaded.
    pub fn dress(&mut self, look: &login::Character, worn: &[u32]) -> Result<(Character, Motions)> {
        let names = self.tables.parts(look, worn);
        let motions = self.tables.select_motions(look, worn, &names);
        let Motions {
            idle,
            walk,
            confirm,
            delete,
            weapon,
        } = motions;
        // The last one is for a race that is chosen for a new character.
        let loaded = [idle, walk, confirm, delete, "113"];
        let mut character = self.assemble(Some(look), &names, &loaded)?;
        character.hide(self.tables.hands(&loaded, weapon));
        Ok((character, motions))
    }

    pub fn cast(&mut self, room: Option<&str>, looks: &[Option<Dressed>]) -> Result<Cast> {
        let room = room.map(|name| self.room(name)).transpose()?;
        let figures = looks.iter().map(|look| match look {
            Some((look, worn)) => {
                let (mut character, motions) = self.dress(look, worn)?;
                character.stand_in_box(look.race == 1);
                Ok((character, Some(motions)))
            }
            None => {
                let mut character = self.empty_slot(&EMPTY_MOTIONS)?;
                character.stand_in_box(false);
                Ok((character, None))
            }
        });
        let figures = figures.collect();
        Ok(Cast { room, figures })
    }

    /// The same for someone in a map, who can do `motions`.
    pub fn person(
        &mut self,
        look: &login::Character,
        outfit: &Outfit,
        motions: &[&'static str],
    ) -> Result<Character> {
        let names = self.tables.wear(look, &outfit.pictures);
        let mut character = self.assemble(Some(look), &names, motions)?;
        character.hide(self.tables.hands(motions, look::weapon_kind(outfit)));
        character.stand_in_box(look.race == 1);
        Ok(character)
    }

    /// A monster, a partner or an NPC.
    pub fn creature(&mut self, pict: u32, motions: &[&'static str]) -> Result<Character> {
        let names = self.tables.creature(pict);
        let names = names.ok_or_else(|| invalid(format!("tampilan {pict} tidak dikenal")))?;
        let mut character = self.assemble(None, &names, motions)?;
        character.stand_in_box(false);
        Ok(character)
    }

    /// One of the partners, whichever comes, and its size.
    pub fn partner(&mut self, motion: &'static str) -> Result<(Character, f32)> {
        let mut result = Err(invalid("tidak ada partner"));
        for _ in 0..20 {
            let i = random(self.tables.partners.len());
            let Some(&(pict, scale)) = self.tables.partners.get(i) else {
                break;
            };
            result = self.creature(pict, &[motion]).map(|c| (c, scale));
            let complete = |c: &Character| c.parts[0].pieces.len() * c.parts[0].clips.len() > 0;
            if result.as_ref().is_ok_and(|(c, _)| complete(c)) {
                break;
            }
        }
        result
    }

    /// `look`: None for a creature.
    fn assemble(
        &mut self,
        look: Option<&login::Character>,
        names: &Parts,
        loaded: &[&'static str],
    ) -> Result<Character> {
        let Self { archives, tables } = self;
        // Whose prefix a part has, and its name without that.
        let own = |name: &str| match look {
            Some(look) => (look.clone(), name.to_owned()),
            None => look::borrowed(name).unwrap_or_else(|| (Default::default(), name.to_owned())),
        };
        let (upper, others) = names.body.split_first().expect("fixed size");
        let (body, upper) = own(upper);
        let Loaded {
            skeleton,
            boxes,
            mut pieces,
            ..
        } = archives.first(&look::body_files(&body, &upper), BODY_ORDER)?;
        for name in others.iter().filter(|n| !n.is_empty()) {
            let (look, name) = own(name);
            match archives.body_piece(&look::body_files(&look, &name), &skeleton) {
                Ok(more) => pieces.extend(more),
                Err(e) => eprintln!("Bagian badan {name} dilewati: {e}"),
            }
        }
        let mut names = names.clone();
        names.body[0] = upper;
        let names = &names;
        let mut parts = vec![Part::new(skeleton, pieces, loaded, |motion| {
            archives.clip(&tables.body_clips(&body, names, motion))
        })];
        for (slot, (name, order)) in names.slots.iter().zip(PART_ORDER).enumerate() {
            let socket = format!("s{slot:02}");
            let mut bones = parts[0].skeleton.bones.iter();
            let there = bones.any(|b| b.socket && b.name == socket.as_bytes());
            if name.is_empty() || !there {
                continue;
            }
            let (own, short) = own(name);
            let mut files = look::slot_files(&own, &short);
            if look.is_none() {
                files.insert(0, format!("{name}.TXT"));
            }
            match archives.first(&files, order) {
                Ok(model) => {
                    let part = Part::new(model.skeleton, model.pieces, loaded, |motion| {
                        archives.clip(&tables.slot_clips(&own, names, &short, motion))
                    });
                    parts.push(Part {
                        socket: Some(socket),
                        scale: scale(&own, slot),
                        ..part
                    });
                }
                Err(e) => eprintln!("Bagian {name} dilewati: {e}"),
            }
        }
        Ok(Character {
            parts,
            boxes,
            motion: "",
            once: false,
            hidden: Vec::new(),
            bare: &[],
            shown: Vec::new(),
            struck: false,
            flung: 0,
        })
    }

    /// A room, which has no motions.
    pub fn room(&mut self, attr: &str) -> Result<Character> {
        self.model(attr, 0, &[], "")
    }

    /// The figure that stands in for a character that does not exist yet.
    pub fn empty_slot(&mut self, motions: &[&'static str]) -> Result<Character> {
        self.model("2018_00_00_00.TXT", BODY_ORDER, motions, "2018_00_")
    }

    /// A model of its own; its clips are called `clips` and the motion. No `clips`: it moves as its own file says.
    pub fn model(
        &mut self,
        attr: &str,
        order: u32,
        motions: &[&'static str],
        clips: &str,
    ) -> Result<Character> {
        let model = self.archives.load(attr, order)?;
        let part = Part::new(model.skeleton, model.pieces, motions, |motion| {
            if clips.is_empty() {
                return parse_clip(&model.file);
            }
            self.archives.clip(&[format!("{clips}{motion}")])
        });
        Ok(Character {
            parts: vec![part],
            boxes: model.boxes,
            motion: "",
            once: false,
            hidden: Vec::new(),
            bare: &[],
            shown: Vec::new(),
            struck: false,
            flung: 0,
        })
    }
}

/// Hats and hair ornaments get smaller on hair that lies flat, `0x8f8cb0`.
fn scale(look: &login::Character, slot: usize) -> f32 {
    let (hat, ornament) = match (look.hair_style, look.gender) {
        (7 | 11, 0) | (14, 1) => (0.96, 0.9),
        (22, 1) => (0.98, 0.95),
        (39 | 40, 1) => (0.99, 0.97),
        (52, _) => (1.0, 1.1),
        _ => (1.0, 1.0),
    };
    match slot {
        2 => hat,
        3 => ornament,
        _ => 1.0,
    }
}

impl Character {
    /// Every picture of it becomes "test.tga", which is black (`0x938230`). To be called before it is uploaded.
    pub fn blacken(&mut self) {
        let black = || Texture {
            width: 1,
            height: 1,
            bgra: vec![0, 0, 0, 255],
        };
        for piece in self.parts.iter_mut().flat_map(|p| &mut p.pieces) {
            piece.texture = black();
            piece.second = piece.second.as_ref().map(|_| black());
        }
    }

    /// One drawable per mesh, in the order [`Self::place`] expects.
    pub fn upload(&self, renderer: &Renderer) -> Vec<Drawable> {
        self.pieces().map(|p| p.upload(renderer, 1)).collect()
    }

    pub fn pieces(&self) -> impl Iterator<Item = &Piece> {
        self.parts.iter().flat_map(|p| &p.pieces)
    }

    /// Starts `motion` unless it is playing already. `fade` is in milliseconds.
    pub fn play(&mut self, motion: &'static str, fade: f32) {
        if self.motion != motion {
            self.motion = motion;
            self.empty_hands();
            self.parts.iter_mut().for_each(|p| p.play(motion, fade));
        }
        self.once = false;
    }

    /// Goes on where `before` is in the same motion, after a change of looks (`0x9318e0`).
    pub fn keep_time(&mut self, before: &Character) {
        for part in &mut self.parts {
            let mut others = before.parts.iter();
            let same = others.find(|p| p.socket == part.socket);
            // The earlier figure may not have had the clip.
            let clip = |p: &Part| p.playing.map(|i| p.clips[i].0);
            let same = same.filter(|p| clip(p) == clip(part));
            part.time = same.filter(|p| p.fade.is_none()).map_or(0.0, |p| p.time);
        }
    }

    /// Lets the next motion start even if it is the one that plays.
    pub fn start_over(&mut self) {
        self.motion = "";
    }

    /// Goes on with the motion of an earlier figure of the same person.
    pub fn take_over(&mut self, before: &Character) {
        self.play(before.motion, 0.0);
        self.once = before.once;
        self.keep_time(before);
    }

    pub fn plays(&self, motion: &str) -> bool {
        self.motion == motion
    }

    /// Milliseconds for the change to `motion` where the client does not give a time itself, `0x8f5400`.
    pub fn usual_fade(&self, motion: &str) -> f32 {
        let common = |m: &str| m.starts_with(['1', '2']);
        match common(self.motion) && common(motion) {
            true => 300.0,
            false => 150.0,
        }
    }

    fn hide(&mut self, hidden: Vec<(&'static str, &'static [&'static str])>) {
        self.hidden = hidden;
        self.empty_hands();
    }

    fn empty_hands(&mut self) {
        if let Some((_, sockets)) = self.hidden.iter().find(|(m, _)| *m == self.motion) {
            self.bare = sockets;
        }
    }

    /// Like [`Self::play`], but stops at the end.
    pub fn play_once(&mut self, motion: &'static str, fade: f32) {
        self.play(motion, fade);
        self.once = true;
    }

    /// Whether `motion` is at its end, or cannot be played at all.
    pub fn ended(&self, motion: &str) -> bool {
        let body = &self.parts[0];
        let clip = body.playing.map(|i| &body.clips[i]);
        let clip = clip.filter(|(playing, _)| *playing == motion);
        clip.is_none_or(|(_, clip)| body.fade.is_none() && body.time >= clip.end())
    }

    /// Whether the clip for `motion` says when it hits.
    pub fn strikes(&self, motion: &str) -> bool {
        let clips = self.parts.iter().flat_map(|p| &p.clips);
        let mut own = clips.filter(|(m, _)| *m == motion);
        own.any(|(_, clip)| clip.events.iter().any(|(_, text)| hits(text)))
    }

    /// Moves the animation on by `dt` seconds. Gives the sounds that it makes meanwhile (`0x900210`, `0x8ffb90`).
    pub fn advance(&mut self, dt: f32) -> Vec<u32> {
        let mut events = Vec::new();
        for part in &mut self.parts {
            part.advance(dt, self.once, &mut events);
        }
        let deeds = events
            .iter()
            .flat_map(|e| shown(&String::from_utf8_lossy(e)));
        self.shown = deeds.collect();
        self.struck = events.iter().any(|e| hits(e));
        self.flung = events.iter().map(|e| count(e, b"REF")).sum();
        let events = events.iter().map(|e| String::from_utf8_lossy(e));
        let sounds = events.flat_map(|e| {
            let commands = e.split(',').filter_map(|c| c.trim().strip_prefix("SE "));
            let ids = commands.filter_map(|id| id.trim().parse().ok());
            ids.collect::<Vec<_>>()
        });
        sounds.collect()
    }

    /// The usual box to click on for a character without its own (`0x8fb1b0`). Titania float.
    pub fn stand_in_box(&mut self, titania: bool) {
        if self.boxes.is_empty() {
            self.boxes.push(HitBox {
                center: [0.0, if titania { 90.0 } else { 70.0 }, 0.0],
                size: [70.0, 140.0, 70.0],
                axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            });
        }
    }

    /// Whether the line from `eye` along `direction` meets one of the boxes of the character at `root`.
    pub fn hit(&self, root: Mat4, eye: Vec3, direction: Vec3) -> bool {
        crosses(&self.boxes, root, eye, direction)
    }

    /// Position and rotation of a named point of a model that stands at the origin.
    pub fn point(&self, name: &str) -> Option<(Vec3, Quat)> {
        let mut bones = self.parts[0].skeleton.bones.iter();
        let bone = bones.find(|b| b.socket && b.name == name.as_bytes())?;
        Some((bone.position.into(), Quat::from_array(bone.rotation)))
    }

    /// The effects of its models, each with the socket of its part, which is empty for the body.
    pub fn effects(&self) -> Vec<(Vec<u8>, u32)> {
        let mut all = Vec::new();
        for part in &self.parts {
            let socket = part.socket.clone().unwrap_or_default().into_bytes();
            for number in part.pieces.iter().map(|p| p.effect.into()) {
                let one = (socket.clone(), number);
                if shows(number) && !all.contains(&one) {
                    all.push(one);
                }
            }
        }
        all
    }

    /// Where a point is, of the body or, after the socket of a part and a space, of that part (`0x97b500`).
    pub fn bone(&self, root: Mat4, name: &[u8]) -> Option<Mat4> {
        let body = &self.parts[0];
        let pose = Pose::new(&body.skeleton, body.clip(), root);
        let mut names = name.split(|&c| c == b' ').filter(|n| !n.is_empty());
        let first = names.next()?;
        let at = pose.socket(&body.skeleton, first)?;
        let Some(name) = names.next() else {
            return Some(at);
        };
        let mut parts = self.parts.iter();
        let part = parts.find(|p| p.socket.as_ref().is_some_and(|s| s.as_bytes() == first))?;
        let at = at * Mat4::from_scale(Vec3::splat(part.scale));
        Pose::new(&part.skeleton, part.clip(), at).socket(&part.skeleton, name)
    }

    /// Puts the character at `root` in its current pose. `alpha`: how solid it is.
    pub fn place(&self, renderer: &Renderer, drawables: &[Drawable], root: Mat4, alpha: f32) {
        let body = &self.parts[0];
        let pose = |p: &Part, root| Pose::new(&p.skeleton, p.clip(), root);
        let body_pose = pose(body, root);
        let mut drawables = drawables.iter();
        for part in &self.parts {
            let at = part.socket.as_ref().and_then(|name| {
                if self.bare.contains(&name.as_str()) {
                    return Some(Mat4::ZERO);
                }
                let at = body_pose.socket(&body.skeleton, name.as_bytes())?;
                Some(at * Mat4::from_scale(Vec3::splat(part.scale)))
            });
            let pose = pose(part, at.unwrap_or(root));
            for (piece, drawable) in part.pieces.iter().zip(&mut drawables) {
                renderer.set_bones(drawable, &pose.palette(&part.skeleton, &piece.mesh), alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::tests::look;

    #[test]
    fn effects_of_motions() {
        assert_eq!(shown("SE 12,EFF 6034, DELEFF"), [Some(6034), None]);
        assert_eq!(shown("EFF 4901 4902"), [Some(4901), Some(4902)]);
        assert!(shown("HIT,EFF").is_empty());
        assert_eq!((count(b"HIT, REF,REF", b"REF"), hits(b"REF")), (2, false));
    }

    #[test]
    fn hands_stay_empty_until_the_next_motion_is_loaded() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let sword = Outfit {
            hands: [vec![0, 0, 2], vec![0; 3]],
            ..Default::default()
        };
        let mut c = wardrobe
            .person(&look(0, 1), &sword, &["111", "135"])
            .unwrap();
        c.play("111", 0.0);
        assert!(c.bare.is_empty());
        for motion in ["135", "113"] {
            c.play(motion, 0.0);
            assert_eq!(c.bare.len(), 4);
        }
    }

    #[test]
    fn piece_keeps_the_meshes_that_fit() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        // Legs of a machine body on a human one: one of the two meshes has bones that are not there.
        let body = wardrobe
            .archives
            .load("06_00_00_00.TXT", 0)
            .unwrap()
            .skeleton;
        let legs = ["00_33_33_00.TXT".to_owned()];
        assert_eq!(wardrobe.archives.load(&legs[0], 0).unwrap().pieces.len(), 2);
        let fitting = wardrobe.archives.body_piece(&legs, &body).unwrap();
        assert_eq!(
            (fitting.len(), &*fitting[0].mesh.name),
            (1, &b"00_33_33"[..])
        );
        assert!(
            wardrobe
                .archives
                .body_piece(&["none.TXT".into()], &body)
                .is_err()
        );
    }

    #[test]
    fn next_motion_starts_after_the_fade() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let mut figure = wardrobe.empty_slot(&["135", "113"]).unwrap();
        figure.play("135", 300.0);
        assert!(figure.parts[0].fade.is_none());
        figure.advance(0.5);
        figure.play("113", 300.0);
        figure.advance(0.2);
        figure.play("113", 300.0);
        assert_eq!(figure.parts[0].clip().unwrap().1, 200.0);
        assert!(figure.parts[0].fade.is_some());
        figure.advance(0.2);
        assert!(figure.parts[0].fade.is_none());
        assert_eq!(figure.parts[0].clip().unwrap().1, 0.0);
        // Loaded for none of its parts: everything goes on.
        figure.play("999", 300.0);
        assert_eq!(figure.parts[0].playing, Some(1));
    }

    #[test]
    fn the_chosen_character_is_heard() {
        let mut wardrobe = Wardrobe::open(Path::new("../../data")).unwrap();
        let (mut woman, motions) = wardrobe.dress(&look(0, 1), &[]).unwrap();
        woman.play(motions.idle, 200.0);
        woman.advance(0.1);
        woman.play_once(motions.confirm, 300.0);
        // The fade, and then the clip with a sound at 833 and at 1469 milliseconds.
        let mut heard = Vec::new();
        for frame in 0..600 {
            for id in woman.advance(0.01) {
                heard.push((frame, id));
            }
        }
        assert_eq!(heard.iter().map(|h| h.1).collect::<Vec<_>>(), [2761; 2]);
        assert!((113..=116).contains(&heard[0].0) && (177..=179).contains(&heard[1].0));
    }

    #[test]
    fn clips_loop_like_the_client() {
        assert_eq!(advance(900.0, 0.1, 1000.0), 1000.0); // exactly the end still shows the last key
        assert!((advance(900.0, 0.15, 1000.0) - 50.0).abs() < 1e-3);
        assert!((advance(0.0, 3.25, 1000.0) - 250.0).abs() < 1e-3);
        assert_eq!(advance(0.0, 0.5, 0.0), 500.0);
    }
}
