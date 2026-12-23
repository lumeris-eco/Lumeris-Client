//! Sound effects and music. From eco.exe: the lists `0x9b68e0` and `0x9b6500`, starting an effect `0x9a4470`, music
//! `0x9221e0`, `0x922440` and `0x9cf4d0`, voices `0x62fa00`, volume `0x9caec0`, the mixer DirectSound.
//!
//! Like the client, the game is silent without a sound device or a file, and says nothing in the window.

use crate::character::need;
use crate::effect::Tone;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eco_assets::archive::Archive;
use eco_assets::asf::parse_asf;
use eco_assets::table::parse_table;
use eco_assets::vc;
use eco_assets::wav::{Pcm, parse_wav};
use eco_assets::wma::decode;
use eco_protocol::script::Script;
use glam::Vec3;
use std::collections::HashMap;
use std::mem::discriminant;
use std::path::{Path, PathBuf};
use std::slice::from_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

/// Any button, and the cross in a title bar.
pub const CLICK: u32 = 2010;
pub const CLOSE: u32 = 2021;
/// Music of the login screen (`0x75e140`) and of the character select screen (`0x672a60`).
pub const LOGIN_MUSIC: u32 = 1000;
pub const SELECT_MUSIC: u32 = 1150;

/// How loud a volume from 0 to 1 is. DirectSound takes hundredths of a decibel.
fn gain(volume: f32) -> f32 {
    if volume <= 0.002 {
        return 0.0;
    }
    let level = (volume.log10() * 3322.0).trunc().clamp(-10000.0, 0.0);
    10f32.powf(level / 2000.0)
}

/// How loud a sound is beside others: its own volume from 0 to 1, and what is left of it on the left and on the right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub own: f32,
    pub sides: [f32; 2],
}

impl Level {
    pub const FULL: Self = Self {
        own: 1.0,
        sides: [1.0; 2],
    };

    /// `pan` from -1, only left, to 1 (`0x9cadf0`).
    fn beside(own: f32, pan: f32) -> Self {
        let quiet = |by: f32| 10f32.powf(-5.0 * by.clamp(0.0, 1.0));
        Self {
            own,
            sides: [quiet(pan), quiet(-pan)],
        }
    }

    /// One in the map (`0x9a375f`, and the buffers of DirectSound). `off`: where it is from the point the camera looks
    /// at. `right`: to the right in the picture.
    pub fn away(off: Vec3, right: Vec3, near: f32, far: f32) -> Self {
        let distance = off.length();
        let own = fading(distance, near, far);
        let less = near / distance.clamp(near, far.max(near)).max(1.0);
        // Guess: the client leaves the sides to Windows.
        let side = off.normalize_or_zero().dot(right);
        let sides = [1.0 - side, 1.0 + side].map(|s| s.clamp(0.0, 1.0).sqrt() * less.min(1.0));
        Self { own, sides }
    }
}

fn fading(distance: f32, near: f32, far: f32) -> f32 {
    match distance {
        d if d < near => 1.0,
        d if d > far => 0.0,
        d => 1.0 - (d - near) / far.max(1.0),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Owner {
    Nobody,
    /// The music waits for it.
    Jingle,
    /// A place of the map, by its number.
    Place(usize),
    /// An effect, which goes on with it: see [`Tone`].
    Effect(Key),
}

/// Empty until its file is read, and None if that failed.
type Sample = Arc<OnceLock<Option<Pcm>>>;

struct Voice {
    id: u32,
    owner: Owner,
    level: Level,
    repeat: bool,
    pcm: Sample,
    /// In frames of the sound.
    at: f64,
    /// Times its own rate.
    pitch: f32,
}

type Key = (u32, usize, usize, u32);

impl Voice {
    fn new(id: u32, owner: Owner, level: Level, repeat: bool, pcm: Sample) -> Self {
        Self {
            id,
            owner,
            level,
            repeat,
            pcm,
            at: 0.0,
            pitch: 1.0,
        }
    }
}

/// Seconds before a piece can be heard: the client first fills that much of its buffer (`0x9e574a`).
const FILL: f64 = 1.0;

/// A piece of music. It starts over for ever.
struct Piece {
    /// None is its end.
    blocks: Receiver<Option<Pcm>>,
    block: Pcm,
    /// Samples taken from the block.
    taken: usize,
    /// Two frames, and how far it is from the first to the second.
    frames: [[f32; 2]; 2],
    part: f64,
    /// Seconds until it can be heard.
    wait: f64,
    failed: bool,
}

impl Piece {
    fn new(blocks: Receiver<Option<Pcm>>) -> Self {
        Self {
            blocks,
            block: Pcm {
                channels: 1,
                rate: 1,
                samples: Vec::new(),
            },
            taken: 0,
            frames: Default::default(),
            part: 1.0,
            wait: FILL,
            failed: false,
        }
    }

    /// None at the end, and while the next block is not there yet.
    fn next(&mut self) -> Option<[f32; 2]> {
        while self.taken >= self.block.samples.len() {
            match self.blocks.try_recv() {
                Ok(Some(block)) => (self.block, self.taken) = (block, 0),
                Ok(None) => {
                    self.wait = FILL;
                    return None;
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.failed = true;
                    return None;
                }
            }
        }
        let frame = &self.block.samples[self.taken..];
        self.taken += self.block.channels;
        Some([frame[0], *frame.get(1).unwrap_or(&frame[0])])
    }

    fn mix(&mut self, out: &mut [f32], channels: usize, rate: u32, gain: f32) {
        for frame in out.chunks_exact_mut(channels) {
            if self.failed {
                return;
            }
            if self.wait > 0.0 {
                self.wait -= 1.0 / f64::from(rate);
                continue;
            }
            // TODO: straight lines between the samples take a little of the highest tones; filter if that is heard.
            while self.part >= 1.0 {
                let next = self.next();
                self.frames = [self.frames[1], next.unwrap_or_default()];
                self.part -= 1.0;
            }
            let [a, b] = self.frames;
            let part = self.part as f32;
            add(frame, [0, 1].map(|i| (a[i] + (b[i] - a[i]) * part) * gain));
            // Nothing has arrived yet: the rate is not known either.
            self.part += match self.block.samples.is_empty() {
                true => 1.0,
                false => f64::from(self.block.rate) / f64::from(rate),
            };
        }
    }
}

/// Adds left and right to one frame of the output. Other speakers stay silent.
fn add(frame: &mut [f32], [left, right]: [f32; 2]) {
    match frame {
        [one] => *one += (left + right) / 2.0,
        [a, b, ..] => {
            *a += left;
            *b += right;
        }
        [] => {}
    }
}

/// Reads and decodes a piece on a thread of its own, which ends with the receiver.
fn stream(path: PathBuf) -> Receiver<Option<Pcm>> {
    let (send, blocks) = sync_channel(8);
    std::thread::spawn(move || {
        let asf = std::fs::read(&path).ok().and_then(|b| parse_asf(&b));
        let Some(mut asf) = asf else {
            return eprintln!("Musik tidak terbaca: {}", path.display());
        };
        // The client stops at the end of the file, while it is about this far behind with playing (`0x9cf661`).
        asf.duration = asf.duration.saturating_sub((FILL * 1000.0) as u64);
        loop {
            if decode(&asf, |pcm| send.send(Some(pcm)).is_ok()).is_none() {
                return eprintln!("Musik tidak bisa diputar: {}", path.display());
            }
            if send.send(None).is_err() {
                return;
            }
        }
    });
    blocks
}

/// Somebody who speaks. The piece has failed when it is over.
struct Speech {
    voice: vc::Voice,
    stay: bool,
    piece: Piece,
}

struct Fade {
    into: bool,
    now: f32,
}

/// What to do with the piece that plays.
#[derive(Debug, PartialEq)]
enum Change {
    Nothing,
    Stop,
    Open(u32),
}

/// Which piece plays, and how one follows the other. `playing` is whether one can be heard, `held` whether a jingle is on.
struct Music {
    /// What a script has made of its volume, which nothing puts back.
    own: f32,
    wanted: u32,
    pending: bool,
    /// The pending one starts without a new fade.
    restart: bool,
    /// Stays when the music stops.
    fade: Option<Fade>,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            own: 1.0,
            wanted: 0,
            pending: false,
            restart: false,
            fade: None,
        }
    }
}

impl Music {
    fn request(&mut self, id: u32, playing: bool, held: bool) -> Change {
        if held {
            (self.wanted, self.pending) = (id, true);
            return Change::Stop;
        }
        if self.wanted == id && playing {
            return Change::Nothing;
        }
        (self.wanted, self.pending) = (id, true);
        if !playing {
            return Change::Stop;
        }
        self.fade_out();
        Change::Nothing
    }

    fn fade_out(&mut self) {
        self.fade = Some(Fade {
            into: false,
            now: self.own,
        });
    }

    fn switch(&mut self, on: bool) -> Change {
        if !on {
            return Change::Stop;
        }
        (self.pending, self.restart) = (true, true);
        Change::Nothing
    }

    fn tick(&mut self, mut playing: bool, on: bool, held: bool) -> Change {
        let mut change = Change::Nothing;
        if playing && let Some(fade) = &mut self.fade {
            let into = fade.into;
            fade.now += if into { 1.0 / 30.0 } else { -1.0 / 30.0 };
            if into && fade.now >= self.own {
                self.fade = None;
            } else if !into && fade.now <= 0.0 {
                self.fade = None;
                (playing, change) = (false, Change::Stop);
            }
        }
        if self.pending && !held && (self.restart || !playing) {
            change = if on {
                Change::Open(self.wanted)
            } else {
                Change::Stop
            };
            if !self.restart {
                self.fade = Some(Fade {
                    into: true,
                    now: 0.0,
                });
            }
            (self.pending, self.restart) = (false, false);
        }
        change
    }

    fn level(&self) -> f32 {
        self.fade.as_ref().map_or(self.own, |f| f.now)
    }
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
    /// Of all voices, from 0 to 1.
    volume: f32,
    piece: Option<Piece>,
    /// The piece waits for a jingle.
    held: bool,
    music_gain: f32,
    speeches: Vec<Speech>,
    speech_gain: f32,
}

impl Mixer {
    fn playing(&self) -> bool {
        let piece = self.piece.as_ref();
        !self.held && piece.is_some_and(|p| p.wait <= 0.0 && !p.failed)
    }

    /// Fills `out`, which has `channels` samples in a frame. The same sound twice is heard twice.
    fn mix(&mut self, out: &mut [f32], channels: usize, rate: u32) {
        out.fill(0.0);
        self.voices.retain_mut(|voice| {
            // Its first time it begins as soon as it is read.
            let Some(pcm) = voice.pcm.get() else {
                return true;
            };
            let Some(Pcm {
                channels: own,
                rate: own_rate,
                samples,
            }) = pcm
            else {
                return false;
            };
            let step = f64::from(*own_rate) / f64::from(rate) * f64::from(voice.pitch);
            let loud = gain(self.volume * voice.level.own);
            let [left, right] = voice.level.sides.map(|side| side * loud);
            let frames = (samples.len() / own) as f64;
            for frame in out.chunks_exact_mut(channels) {
                if voice.repeat && voice.at >= frames && frames > 0.0 {
                    voice.at %= frames;
                }
                let first = voice.at as usize * own;
                if first >= samples.len() {
                    break;
                }
                let part = voice.at.fract() as f32;
                // The one after the last frame is silence.
                let value = |side: usize| {
                    let i = first + side.min(own - 1);
                    let next = samples.get(i + own).copied().unwrap_or(0.0);
                    samples[i] + (next - samples[i]) * part
                };
                add(frame, [value(0) * left, value(1) * right]);
                voice.at += step;
            }
            voice.repeat && !samples.is_empty() || (voice.at as usize) * own < samples.len()
        });
        if let Some(piece) = self.piece.as_mut().filter(|_| !self.held) {
            piece.mix(out, channels, rate, self.music_gain);
        }
        for speech in &mut self.speeches {
            speech.piece.mix(out, channels, rate, self.speech_gain);
        }
        self.speeches.retain(|s| !s.piece.failed);
        out.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
    }
}

const MUSIC_LIST: &str = "sound_bgm.csv";

pub struct Sound {
    data: PathBuf,
    files: HashMap<u32, PathBuf>,
    pieces: HashMap<u32, PathBuf>,
    music: Music,
    music_on: bool,
    /// Sixtieths of a second that have not counted yet.
    ticks: f32,
    /// The client reads the file each time.
    loaded: HashMap<u32, Sample>,
    mixer: Arc<Mutex<Mixer>>,
    /// None: nothing can be heard.
    stream: Option<cpal::Stream>,
    /// The device has changed so that the stream is of no use any more.
    lost: Arc<AtomicBool>,
    /// Those of effects that have begun and may have ended already.
    held: Vec<Key>,
    #[cfg(test)]
    pub played: Vec<u32>,
}

/// `sound.csv` or `sound_bgm.csv`: the first row of an id counts. An effect's first digit names the file.
fn files(data: &Path, list: &str) -> std::io::Result<HashMap<u32, PathBuf>> {
    let mut archive = Archive::open(&data.join("xls/table"))?;
    let mut files = HashMap::new();
    let music = list == MUSIC_LIST;
    for row in parse_table(&need(from_mut(&mut archive), list.as_bytes())?) {
        let id = row.get(1).map_or("", |id| id.trim());
        let Ok(number) = id.parse::<u32>() else {
            continue;
        };
        let kind = match id.as_bytes()[0] {
            b'1' => "bgm",
            b'4' => "jin",
            _ => "se",
        };
        let path = data.join(match music {
            true => format!("sound/bgm_{number:02}.wma"),
            false => format!("sound/{kind}_{number:04}.wav"),
        });
        files.entry(number).or_insert(path);
    }
    Ok(files)
}

impl Sound {
    /// Silent until [`Self::start`].
    pub fn load(data: &Path, music_on: bool) -> Self {
        let list = |name| {
            files(data, name).unwrap_or_else(|e| {
                eprintln!("{name} tidak terbaca: {e}");
                HashMap::new()
            })
        };
        Self {
            data: data.to_owned(),
            files: list("sound.csv"),
            pieces: list(MUSIC_LIST),
            music: Music::default(),
            music_on,
            ticks: 0.0,
            loaded: HashMap::new(),
            mixer: Arc::default(),
            stream: None,
            lost: Arc::default(),
            held: Vec::new(),
            #[cfg(test)]
            played: Vec::new(),
        }
    }

    pub fn start(&mut self) {
        self.stream = self
            .connect()
            .inspect_err(|e| eprintln!("Tanpa suara: {e}"))
            .ok();
        if self.stream.is_none() {
            *self.mixer() = Mixer::default();
        }
    }

    fn connect(&self) -> Result<cpal::Stream, cpal::Error> {
        let device = cpal::default_host().default_output_device();
        let device = device.ok_or(cpal::ErrorKind::DeviceNotAvailable)?;
        let config = device.default_output_config()?.config();
        let (channels, rate) = (usize::from(config.channels), config.sample_rate);
        let mixer = self.mixer.clone();
        let lost = self.lost.clone();
        let stream = device.build_output_stream(
            config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                lock(&mixer).mix(out, channels, rate);
            },
            move |e| match e.kind() {
                cpal::ErrorKind::StreamInvalidated | cpal::ErrorKind::DeviceNotAvailable => {
                    lost.store(true, Ordering::Relaxed);
                }
                // The others go on by themselves: a gap, or another device that took over.
                _ => {}
            },
            None,
        )?;
        stream.play()?;
        Ok(stream)
    }

    fn mixer(&self) -> MutexGuard<'_, Mixer> {
        lock(&self.mixer)
    }

    /// Volumes go from 0 to 100, and also count for what is playing already.
    pub fn update(
        &mut self,
        dt: f32,
        volume: i32,
        music_on: bool,
        music_volume: i32,
        voice_volume: i32,
    ) {
        if self.music_on != music_on {
            self.music_on = music_on;
            let change = self.music.switch(music_on);
            self.change(change);
        }
        // The client counts frames, however fast they come; here they are those of a 60 Hz screen.
        self.ticks += dt * 60.0;
        while self.ticks >= 1.0 {
            self.ticks -= 1.0;
            let mut mixer = self.mixer();
            let jingle = |v: &Voice| v.owner == Owner::Jingle;
            let over = mixer.held && !mixer.voices.iter().any(jingle);
            mixer.held &= !over;
            let (playing, held) = (mixer.playing(), mixer.held);
            drop(mixer);
            // A piece that was about to end does not come back (`0x9223c0`).
            if over && self.music.fade.as_ref().is_some_and(|f| !f.into) {
                self.change(Change::Stop);
            }
            let change = self.music.tick(playing, music_on, held);
            self.change(change);
        }
        let level = self.music.level();
        let mut mixer = self.mixer();
        mixer.volume = volume as f32 * 0.01;
        mixer.music_gain = gain(music_volume as f32 * 0.01 * level);
        mixer.speech_gain = gain(voice_volume as f32 * 0.01);
        drop(mixer);
        // TODO: tried once, so sound stays away if no device is left; try again later if players miss it.
        if self.lost.swap(false, Ordering::Relaxed) {
            self.start();
        }
    }

    /// Lets this piece follow the one that plays.
    pub fn play_music(&mut self, id: u32) {
        #[cfg(test)]
        self.played.push(id);
        let mixer = self.mixer();
        let (playing, held) = (mixer.playing(), mixer.held);
        drop(mixer);
        let change = self.music.request(id, playing, held);
        self.change(change);
    }

    fn change(&mut self, change: Change) {
        let piece = match change {
            Change::Nothing => return,
            Change::Stop => None,
            Change::Open(id) => self.pieces.get(&id).filter(|_| self.stream.is_some()),
        };
        let piece = piece.map(|path| Piece::new(stream(path.clone())));
        // Until the volume is set for it.
        let mut mixer = self.mixer();
        (mixer.piece, mixer.music_gain) = (piece, 0.0);
    }

    pub fn play(&mut self, id: u32) {
        self.voice(id, Owner::Nobody, Level::FULL, false);
    }

    /// Ends those of the same kind that do not `stay` (`0x62f360`, `0x5773d0`).
    pub fn speak(&mut self, voice: vc::Voice, stay: bool) {
        // Nothing would ever take it away again.
        if self.stream.is_none() && !cfg!(test) {
            return;
        }
        let (send, blocks) = sync_channel(1);
        let data = self.data.clone();
        std::thread::spawn(move || match voice.read(&data) {
            // It may have been stopped already.
            Ok(Some(pcm)) => drop(send.send(Some(pcm))),
            _ => eprintln!("Suara tidak terbaca: {voice:?}"),
        });
        let mut mixer = self.mixer();
        let other = |s: &Speech| discriminant(&s.voice) != discriminant(&voice);
        mixer.speeches.retain(|s| s.stay || other(s));
        mixer.speeches.push(Speech {
            voice,
            stay,
            piece: Piece {
                wait: 0.0,
                ..Piece::new(blocks)
            },
        });
    }

    /// What a script asks for (`0x885c30`, `0x885b60`, `0x9222c0`). `on`: whether sounds are wanted.
    pub fn obey(&mut self, script: &Script, on: bool) {
        let level =
            |volume: i32, pan: u8| Level::beside(volume as f32 * 0.01, f32::from(pan) * 0.02 - 1.0);
        match *script {
            Script::Sound {
                id,
                repeat,
                volume,
                pan,
            } if on => self.voice(id, Owner::Nobody, level(volume, pan), repeat),
            Script::Jingle(id) if on => {
                self.voice(id, Owner::Jingle, Level::FULL, false);
                self.mixer().held = true;
            }
            Script::StopSound(id) => {
                let mut mixer = self.mixer();
                if let Some(i) = mixer.voices.iter().position(|v| v.id == id) {
                    mixer.voices.remove(i);
                }
            }
            Script::ChangeSound { id, volume, pan } => {
                let mut mixer = self.mixer();
                if let Some(voice) = mixer.voices.iter_mut().find(|v| v.id == id) {
                    voice.level = level(volume, pan);
                }
            }
            Script::StopJingle => self.mixer().voices.retain(|v| v.owner != Owner::Jingle),
            Script::StopMusic => self.music.fade_out(),
            Script::Voice { id, stay } => self.speak(vc::Voice::Event(id), stay),
            Script::StopVoice(id) => {
                let event = vc::Voice::Event(id);
                self.mixer().speeches.retain(|s| s.voice != event);
            }
            Script::MusicVolume(volume) => {
                self.music.own = (volume as f32 * 0.01).clamp(0.0, 1.0);
            }
            _ => {}
        }
    }

    /// Whether it still plays; it does so at this level from now on.
    pub fn set_place(&mut self, place: usize, level: Level) -> bool {
        let mut mixer = self.mixer();
        let mut voices = mixer.voices.iter_mut();
        let voice = voices.find(|v| v.owner == Owner::Place(place));
        voice.map(|v| v.level = level).is_some()
    }

    pub fn stop_place(&mut self, place: usize) {
        let mut mixer = self.mixer();
        mixer.voices.retain(|v| v.owner != Owner::Place(place));
    }

    /// Stops all effects and voices, for another map (`0x9a3c30`, `0x62ff70`). Music that waits for a jingle goes on.
    pub fn silence(&mut self) {
        let mut mixer = self.mixer();
        mixer.voices.clear();
        mixer.speeches.clear();
    }

    pub fn voice(&mut self, id: u32, owner: Owner, level: Level, repeat: bool) {
        #[cfg(test)]
        self.played.push(id);
        if let Some(pcm) = self.sample(id) {
            let voice = Voice::new(id, owner, level, repeat, pcm);
            self.mixer().voices.push(voice);
        }
    }

    /// The sounds that effects make now: each begins once and stops when it is not among them any more (`0x9ba820`).
    pub fn hold(&mut self, tones: &[Tone]) {
        let there = |key: &Key| tones.iter().any(|t| t.key == *key);
        self.held.retain(there);
        let mut fresh = Vec::new();
        for tone in tones {
            if !self.held.contains(&tone.key) {
                self.held.push(tone.key);
                let owner = Owner::Effect(tone.key);
                fresh.extend(self.sample(tone.id).map(|pcm| Voice {
                    pitch: tone.pitch,
                    ..Voice::new(tone.id, owner, tone.level, tone.looped, pcm)
                }));
            }
        }
        let mut mixer = self.mixer();
        mixer.voices.extend(fresh);
        mixer.voices.retain_mut(|voice| {
            let Owner::Effect(key) = voice.owner else {
                return true;
            };
            let tone = tones.iter().find(|t| t.key == key);
            voice.level = tone.map_or(voice.level, |t| t.level);
            tone.is_some()
        });
    }

    fn sample(&mut self, id: u32) -> Option<Sample> {
        self.stream.as_ref()?;
        if let Some(sample) = self.loaded.get(&id) {
            return Some(sample.clone());
        }
        let (file, sample) = (self.files.get(&id)?.clone(), Sample::default());
        self.loaded.insert(id, sample.clone());
        let read = sample.clone();
        std::thread::spawn(move || {
            let bytes = std::fs::read(file).ok();
            let _ = read.set(bytes.and_then(|bytes| parse_wav(&bytes)));
        });
        Some(sample)
    }
}

fn lock(mixer: &Mutex<Mixer>) -> MutexGuard<'_, Mixer> {
    mixer.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The levels that the client's formula gives, in hundredths of a decibel.
    #[test]
    fn volume_is_that_of_the_client() {
        for (volume, level) in [
            (1.0, 0.0),
            (0.9, -152.0),
            (0.7, -514.0),
            (0.5, -1000.0),
            (0.25, -2000.0),
            (0.1, -3322.0),
            (0.01, -6644.0),
        ] {
            let got = gain(volume).log10() * 2000.0;
            assert!((got - level).abs() < 0.5, "{volume}: {got}");
        }
        assert_eq!((gain(0.0), gain(0.002)), (0.0, 0.0));
    }

    #[test]
    fn mixes_resamples_and_forgets() {
        let pcm = |channels, rate, samples: &[f32]| {
            let pcm = Arc::new(OnceLock::from(Some(Pcm {
                channels,
                rate,
                samples: samples.to_vec(),
            })));
            Voice::new(1, Owner::Nobody, Level::FULL, false, pcm)
        };
        let mut mixer = Mixer {
            volume: 1.0,
            ..Default::default()
        };
        // One channel at half the rate, and two channels at the same rate.
        mixer.voices.push(pcm(1, 100, &[0.2, 0.4]));
        mixer.voices.push(pcm(2, 200, &[0.1, 0.0, 0.1, 0.9]));
        let mut out = [9.0; 12];
        mixer.mix(&mut out, 2, 200);
        let expected = [0.3, 0.2, 0.4, 1.0, 0.4, 0.4, 0.2, 0.2, 0.0, 0.0, 0.0, 0.0];
        for (a, b) in out.iter().zip(expected) {
            assert!((a - b).abs() < 1e-6, "{out:?}");
        }
        assert!(mixer.voices.is_empty());
        // In two steps it is the same, and other speakers stay silent.
        mixer.voices.push(pcm(1, 100, &[0.2, 0.4]));
        let mut out = [9.0; 6];
        mixer.mix(&mut out[..3], 3, 200);
        mixer.mix(&mut out[3..], 3, 200);
        assert!((out[3] - 0.3).abs() < 1e-6 && out[2] == 0.0 && out[5] == 0.0);
        // One of an effect goes on for ever, softer and twice as fast.
        mixer.voices = vec![Voice {
            repeat: true,
            pitch: 2.0,
            level: Level {
                own: 1.0,
                sides: [0.5; 2],
            },
            ..pcm(1, 100, &[0.2, 0.4])
        }];
        let mut out = [0.0; 5];
        mixer.mix(&mut out, 1, 200);
        let expected = [0.1, 0.2, 0.1, 0.2, 0.1];
        assert!(out.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-6));
        assert_eq!(mixer.voices.len(), 1);
        // Half as loud is 10 dB less.
        mixer.voices = vec![Voice {
            repeat: true,
            level: Level {
                own: 0.5,
                sides: [1.0, 0.0],
            },
            ..pcm(1, 200, &[0.2, 0.4])
        }];
        let mut out = [9.0; 10];
        mixer.mix(&mut out, 2, 200);
        let half = 10f32.powf(-0.5);
        assert!(
            (out[8] - 0.2 * half).abs() < 1e-6 && out[9] == 0.0,
            "{out:?}"
        );
        assert_eq!(mixer.voices.len(), 1);
        // One whose file is still being read waits for it, and then begins at its start; one without a file goes.
        let (late, broken) = (Sample::default(), Sample::default());
        let voice = |pcm: &Sample| Voice::new(1, Owner::Nobody, Level::FULL, false, pcm.clone());
        mixer.voices = vec![voice(&late), voice(&broken)];
        let mut out = [9.0; 2];
        mixer.mix(&mut out, 1, 200);
        assert_eq!((out, mixer.voices.len()), ([0.0; 2], 2));
        let samples = vec![0.2, 0.4];
        let pcm = Pcm {
            channels: 1,
            rate: 200,
            samples,
        };
        assert!(late.set(Some(pcm)).is_ok() && broken.set(None).is_ok());
        mixer.mix(&mut out, 1, 200);
        assert_eq!((out, mixer.voices.len()), ([0.2, 0.4], 0));
    }

    #[test]
    fn a_script_holds_the_music_back() {
        let mut m = Music {
            own: 0.5,
            ..Default::default()
        };
        m.request(1000, false, false);
        m.tick(false, true, false);
        (0..15).for_each(|_| assert_eq!(m.tick(true, true, false), Change::Nothing));
        assert!(m.fade.is_none() && m.level() == 0.5);
        // A wish during a jingle waits for its end.
        assert_eq!(m.request(1010, false, true), Change::Stop);
        assert_eq!(m.tick(false, true, true), Change::Nothing);
        assert_eq!(m.tick(false, true, false), Change::Open(1010));
    }

    #[test]
    fn a_script_changes_and_stops_sounds() {
        let mut sound = Sound::load(Path::new("../../data"), false);
        let voice = |id, owner| {
            let pcm = Arc::new(OnceLock::from(Some(Pcm {
                channels: 1,
                rate: 1,
                samples: vec![0.0],
            })));
            Voice::new(id, owner, Level::FULL, true, pcm)
        };
        let all = [
            voice(7, Owner::Nobody),
            voice(7, Owner::Nobody),
            voice(8, Owner::Jingle),
            voice(9, Owner::Place(0)),
        ];
        sound.mixer().voices.extend(all);
        sound.mixer().held = true;
        let ids = |s: &Sound| s.mixer().voices.iter().map(|v| v.id).collect::<Vec<_>>();
        // Only the first one with that number.
        let change = Script::ChangeSound {
            id: 7,
            volume: 50,
            pan: 50,
        };
        sound.obey(&change, true);
        let own = |i: usize| sound.mixer().voices[i].level.own;
        assert_eq!((own(0), own(1)), (0.5, 1.0));
        sound.obey(&Script::StopSound(7), true);
        assert_eq!(ids(&sound), [7, 8, 9]);
        sound.stop_place(0);
        sound.obey(&Script::StopJingle, true);
        assert_eq!(ids(&sound), [7]);
        // The music goes on once the jingle is over.
        assert!(sound.mixer().held);
        sound.update(0.1, 100, false, 100, 100);
        assert!(!sound.mixer().held);
        sound.silence();
        assert_eq!(ids(&sound), [0; 0]);
    }

    #[test]
    fn voices_follow_each_other() {
        let mut sound = Sound::load(Path::new("../../data"), false);
        let event = |id, stay| Script::Voice { id, stay };
        let count = |s: &Sound| s.mixer().speeches.len();
        // Sounds are off, which does not matter to voices.
        sound.obey(&event(100, true), false);
        sound.obey(&event(100, false), false);
        let line = vc::Voice::Line {
            talk: 10003,
            line: 1,
            long: true,
        };
        sound.speak(line, false);
        assert_eq!(count(&sound), 3);
        sound.obey(&event(u32::MAX, false), false);
        let left: Vec<_> = sound.mixer().speeches.iter().map(|s| s.voice).collect();
        let wanted = [vc::Voice::Event(100), line, vc::Voice::Event(u32::MAX)];
        assert_eq!(left, wanted);
        sound.obey(&Script::StopVoice(100), false);
        assert_eq!(count(&sound), 2);
        sound.silence();
        assert_eq!(count(&sound), 0);

        // It is heard as loud as the option says, without a wait, until its end.
        let loudest = |volume| {
            sound.obey(&event(100, false), false);
            sound.update(0.0, 100, false, 100, volume);
            let (mut loudest, mut out) = (0f32, [0.0; 4800]);
            for _ in 0..3000 {
                sound.mixer().mix(&mut out, 1, 48000);
                loudest = out.iter().fold(loudest, |m, v| m.max(v.abs()));
                if count(&sound) == 0 {
                    return loudest;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("it does not end");
        };
        let [full, half, off] = [100, 50, 0].map(loudest);
        assert!(full > 0.05 && off == 0.0, "{full} {off}");
        assert!((half / full - 10f32.powf(-0.5)).abs() < 1e-3);
    }

    #[test]
    fn far_away_is_quiet() {
        let level = |x| Level::away(Vec3::new(x, 0.0, 0.0), Vec3::X, 500.0, 10000.0);
        assert_eq!(level(100.0).own, 1.0);
        assert!((level(5500.0).own - 0.5).abs() < 1e-6);
        assert_eq!(level(10001.0).own, 0.0);
        let [left, right] = level(1000.0).sides;
        assert!(left == 0.0 && right > 0.0);
    }

    #[test]
    fn one_piece_fades_out_before_the_next() {
        let mut m = Music::default();
        assert_eq!(m.request(1000, false, false), Change::Stop);
        assert_eq!(m.tick(false, true, false), Change::Open(1000));
        // Nothing moves while the buffer fills.
        assert_eq!(
            (m.tick(false, true, false), m.level()),
            (Change::Nothing, 0.0)
        );
        (0..29).for_each(|_| assert_eq!(m.tick(true, true, false), Change::Nothing));
        assert!(m.level() < 1.0);
        m.tick(true, true, false);
        assert!(m.fade.is_none());
        assert_eq!(m.request(1000, true, false), Change::Nothing);
        assert!(!m.pending);
        m.request(1150, true, false);
        (0..15).for_each(|_| assert_eq!(m.tick(true, true, false), Change::Nothing));
        assert!((m.level() - 0.5).abs() < 1e-5);
        // Another wish starts the fade again.
        m.request(1010, true, false);
        (0..29).for_each(|_| assert_eq!(m.tick(true, true, false), Change::Nothing));
        assert_eq!(m.tick(true, true, false), Change::Open(1010));
        assert_eq!(m.level(), 0.0);
        // The end of a piece cuts its fade short.
        (0..30).for_each(|_| assert_eq!(m.tick(true, true, false), Change::Nothing));
        m.request(1000, true, false);
        m.tick(true, true, false);
        assert_eq!(m.tick(false, true, false), Change::Open(1000));
    }

    #[test]
    fn switching_music_off_and_on() {
        let mut m = Music::default();
        // Off from the start: it is remembered, and fades in once it is on.
        m.request(1000, false, false);
        assert_eq!(m.tick(false, false, false), Change::Stop);
        assert_eq!(m.switch(true), Change::Nothing);
        assert_eq!(
            (m.tick(false, true, false), m.level()),
            (Change::Open(1000), 0.0)
        );
        (0..30).for_each(|_| assert_eq!(m.tick(true, true, false), Change::Nothing));
        // Later there is no fade.
        assert_eq!(m.switch(false), Change::Stop);
        assert_eq!(m.tick(false, false, false), Change::Nothing);
        m.switch(true);
        assert_eq!(
            (m.tick(false, true, false), m.level()),
            (Change::Open(1000), 1.0)
        );
    }

    #[test]
    fn a_piece_waits_crosses_blocks_and_starts_over() {
        let (send, blocks) = sync_channel(9);
        let pcm = |samples: &[f32]| {
            Some(Pcm {
                channels: 2,
                rate: 2,
                samples: samples.to_vec(),
            })
        };
        for _ in 0..2 {
            send.send(pcm(&[0.2, 0.0])).unwrap();
            send.send(pcm(&[0.4, 0.1])).unwrap();
            send.send(None).unwrap();
        }
        drop(send);
        let mut mixer = Mixer {
            piece: Some(Piece::new(blocks)),
            music_gain: 1.0,
            ..Default::default()
        };
        let mut heard = Vec::new();
        for _ in 0..40 {
            let mut out = [0.0; 2];
            mixer.mix(&mut out, 2, 4);
            heard.push(out[0]);
        }
        // A second of silence, up from nothing in half steps, down again, and the same once more.
        let once = |from: usize| -> Vec<f32> { heard[from..from + 14].to_vec() };
        assert!(heard[..4].iter().all(|v| *v == 0.0), "{heard:?}");
        let loud = heard.iter().filter(|v| **v > 0.35).count();
        assert_eq!(loud, 2, "{heard:?}");
        assert!(once(0).iter().any(|v| (v - 0.3).abs() < 1e-6), "{heard:?}");
        assert!(!mixer.playing() && mixer.piece.as_ref().unwrap().failed);
    }

    #[test]
    fn the_list_names_the_files() {
        let music = files(Path::new("../../data"), MUSIC_LIST).unwrap();
        assert!(
            [LOGIN_MUSIC, SELECT_MUSIC]
                .iter()
                .all(|id| music[id].exists())
        );
        assert!(!music.contains_key(&1192));
        let files = files(Path::new("../../data"), "sound.csv").unwrap();
        for (id, name) in [
            (CLICK, "se_2010.wav"),
            (CLOSE, "se_2021.wav"),
            (2761, "se_2761.wav"),
            (4002, "jin_4002.wav"),
        ] {
            assert!(files[&id].ends_with(name) && files[&id].exists());
        }
        assert!(!files.contains_key(&3500));
    }
}
