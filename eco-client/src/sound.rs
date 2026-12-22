//! Sound effects. From eco.exe: the list `0x9b68e0`, starting one `0x9a4470`, volume `0x9caec0`, the mixer DirectSound.
//!
//! Like the client, the game is silent without a sound device or a file, and says nothing in the window.

use crate::character::need;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eco_assets::archive::Archive;
use eco_assets::table::parse_table;
use eco_assets::wav::{Pcm, parse_wav};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::slice::from_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Any button, and the cross in a title bar.
pub const CLICK: u32 = 2010;
pub const CLOSE: u32 = 2021;

/// How loud a volume from 0 to 1 is. DirectSound takes hundredths of a decibel.
fn gain(volume: f32) -> f32 {
    if volume <= 0.002 {
        return 0.0;
    }
    let level = (volume.log10() * 3322.0).trunc().clamp(-10000.0, 0.0);
    10f32.powf(level / 2000.0)
}

struct Voice {
    pcm: Arc<Pcm>,
    /// In frames of the sound.
    at: f64,
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
    gain: f32,
}

impl Mixer {
    /// Fills `out`, which has `channels` samples in a frame. The same sound twice is heard twice.
    fn mix(&mut self, out: &mut [f32], channels: usize, rate: u32) {
        out.fill(0.0);
        for voice in &mut self.voices {
            let Pcm {
                channels: own,
                rate: own_rate,
                samples,
            } = &*voice.pcm;
            let step = f64::from(*own_rate) / f64::from(rate);
            for frame in out.chunks_exact_mut(channels) {
                let first = voice.at as usize * own;
                if first >= samples.len() {
                    break;
                }
                let part = voice.at.fract() as f32;
                // The one after the last frame is silence.
                let value = |side: usize| {
                    let i = first + side.min(own - 1);
                    let next = samples.get(i + own).copied().unwrap_or(0.0);
                    (samples[i] + (next - samples[i]) * part) * self.gain
                };
                match frame {
                    [one] => *one += (value(0) + value(1)) / 2.0,
                    [left, right, ..] => {
                        *left += value(0);
                        *right += value(1);
                    }
                    [] => {}
                }
                voice.at += step;
            }
        }
        self.voices
            .retain(|v| (v.at as usize) * v.pcm.channels < v.pcm.samples.len());
        out.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
    }
}

pub struct Sound {
    files: HashMap<u32, PathBuf>,
    /// The client reads the file each time.
    loaded: HashMap<u32, Arc<Pcm>>,
    mixer: Arc<Mutex<Mixer>>,
    /// None: nothing can be heard.
    stream: Option<cpal::Stream>,
    /// The device has changed so that the stream is of no use any more.
    lost: Arc<AtomicBool>,
    #[cfg(test)]
    pub played: Vec<u32>,
}

/// `sound.csv`: the first row of an id counts, and the id's first digit names the file.
fn files(data: &Path) -> std::io::Result<HashMap<u32, PathBuf>> {
    let mut archive = Archive::open(&data.join("xls/table"))?;
    let mut files = HashMap::new();
    for row in parse_table(&need(from_mut(&mut archive), b"sound.csv")?) {
        let id = row.get(1).map_or("", |id| id.trim());
        let Ok(number) = id.parse::<u32>() else {
            continue;
        };
        let kind = match id.as_bytes()[0] {
            b'1' => "bgm",
            b'4' => "jin",
            _ => "se",
        };
        let path = data.join(format!("sound/{kind}_{number:04}.wav"));
        files.entry(number).or_insert(path);
    }
    Ok(files)
}

impl Sound {
    /// Silent until [`Self::start`].
    pub fn load(data: &Path) -> Self {
        let files = files(data).unwrap_or_else(|e| {
            eprintln!("Daftar suara tidak terbaca: {e}");
            HashMap::new()
        });
        Self {
            files,
            loaded: HashMap::new(),
            mixer: Arc::default(),
            stream: None,
            lost: Arc::default(),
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
            self.mixer().voices.clear();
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

    /// `volume` goes from 0 to 100, and also counts for what is playing already.
    pub fn update(&mut self, volume: i32) {
        self.mixer().gain = gain(volume as f32 * 0.01);
        // TODO: tried once, so sound stays away if no device is left; try again later if players miss it.
        if self.lost.swap(false, Ordering::Relaxed) {
            self.start();
        }
    }

    pub fn play(&mut self, id: u32) {
        #[cfg(test)]
        self.played.push(id);
        if self.stream.is_none() {
            return;
        }
        if !self.loaded.contains_key(&id) {
            let Some(bytes) = self.files.get(&id).and_then(|p| std::fs::read(p).ok()) else {
                return;
            };
            let Some(pcm) = parse_wav(&bytes) else {
                return;
            };
            self.loaded.insert(id, Arc::new(pcm));
        }
        let pcm = self.loaded[&id].clone();
        self.mixer().voices.push(Voice { pcm, at: 0.0 });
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
        let pcm = |channels, rate, samples: &[f32]| Voice {
            pcm: Arc::new(Pcm {
                channels,
                rate,
                samples: samples.to_vec(),
            }),
            at: 0.0,
        };
        let mut mixer = Mixer {
            gain: 1.0,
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
    }

    #[test]
    fn the_list_names_the_files() {
        let files = files(Path::new("../../data")).unwrap();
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
