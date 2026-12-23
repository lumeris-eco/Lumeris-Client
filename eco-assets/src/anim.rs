//! Animation clips (`*/anim`): keys for named bones. Ported from eco.exe: loader `0x52d950`/`0x52d550`, key search
//! `0x52da30`, interpolation `0x52dae0`, cross-fade `0x52e2a0`, events `0x52dfb0`.

use crate::mrb::{Block, Name, Slot, blocks, f32s, names, until_nul};

const ANIMATION: u32 = 3;

pub struct Clip {
    /// One track per name. A name can repeat; the client then uses the last one.
    pub bones: Vec<Name>,
    /// Milliseconds, shared by all tracks. Never empty.
    pub times: Vec<f32>,
    /// `bones.len() * times.len()` keys, track by track.
    keys: Vec<Transform>,
    /// What happens at a time in milliseconds, such as `SE 2761` for a sound.
    pub events: Vec<(f32, Name)>,
}

/// Relative to the parent bone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub position: [f32; 3],
    /// Quaternion x, y, z, w; not always of length 1.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

/// None if there is no complete animation block. Like the client, only the first one counts.
pub fn parse_clip(bytes: &[u8]) -> Option<Clip> {
    let blocks = blocks(bytes)?;
    clip(blocks.iter().find(|b| b.kind == ANIMATION)?)
}

fn clip(b: &Block) -> Option<Clip> {
    let bones = names(b.slots[0]?);
    let times = b.slots[1]?;
    let times = (0..times.count)
        .map(|i| Some(u32::from_le_bytes(*times.row(i, 4)?.first_chunk()?) as f32))
        .collect::<Option<Vec<_>>>()?;
    let (positions, rotations, scales) = (b.slots[5]?, b.slots[6]?, b.slots[7]?);
    let rows: Slot = b.slots[8]?;
    let count = bones.len().checked_mul(times.len())?;
    if times.is_empty() || rows.count != bones.len() || rows.data.len() != count.checked_mul(6)? {
        return None;
    }
    let keys = rows
        .data
        .chunks_exact(6)
        .map(|k| {
            let index = |i: usize| u16::from_le_bytes([k[i * 2], k[i * 2 + 1]]) as usize;
            Some(Transform {
                position: f32s(positions.row(index(0), 12)?),
                rotation: f32s(rotations.row(index(1), 16)?),
                scale: f32s(scales.row(index(2), 12)?),
            })
        })
        .collect::<Option<_>>()?;
    let events = b.slots[3]
        .filter(|s| s.stride == 68)
        .into_iter()
        .flat_map(|s| {
            (0..s.count).filter_map(move |i| {
                let r = s.row(i, 68)?;
                let time = u32::from_le_bytes(*r.first_chunk()?) as f32;
                Some((time, until_nul(&r[4..]).to_vec()))
            })
        });
    Some(Clip {
        bones,
        times,
        keys,
        events: events.collect(),
    })
}

impl Clip {
    /// Moves nothing: what the client plays from a file without an animation (`0x52d950` calls that a success).
    pub fn empty() -> Self {
        Self {
            bones: Vec::new(),
            times: vec![0.0],
            keys: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Time of the last key.
    pub fn end(&self) -> f32 {
        self.times[self.times.len() - 1]
    }

    /// The transform of one track at `time` milliseconds. After the last key it holds that key.
    pub fn sample(&self, track: usize, time: f32) -> Transform {
        let n = self.times.len();
        let keys = &self.keys[track * n..][..n];
        let Some(j) = (1..n).find(|&j| time < self.times[j]) else {
            return keys[n - 1];
        };
        let (a, b) = (keys[j - 1], keys[j]);
        let (start, end) = (self.times[j - 1], self.times[j]);
        let f = (time - start) / (end - start);
        let line = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f);
        Transform {
            position: line(a.position, b.position),
            rotation: slerp(a.rotation, b.rotation, f),
            scale: line(a.scale, b.scale),
        }
    }

    /// The clip that leads from this one at `time` to the start of `next`, `length` milliseconds long. It moves only
    /// bones that both have (`0x52e040`); None if there are none.
    pub fn fade(&self, time: f32, next: &Self, length: f32) -> Option<Self> {
        let (mut bones, mut keys) = (Vec::new(), Vec::new());
        for (track, name) in self.bones.iter().enumerate() {
            // The first one of a repeated name, although playing uses the last.
            if let Some(to) = next.bones.iter().position(|b| b == name) {
                bones.push(name.clone());
                keys.extend([self.sample(track, time), next.sample(to, next.times[0])]);
            }
        }
        (!bones.is_empty()).then(|| Self {
            bones,
            times: vec![0.0, length],
            keys,
            events: Vec::new(),
        })
    }
}

/// As in the client, the result is not normalised.
fn slerp(a: [f32; 4], mut b: [f32; 4], f: f32) -> [f32; 4] {
    let mut dot: f32 = a.iter().zip(&b).map(|(a, b)| a * b).sum();
    if dot < 0.0 {
        (b, dot) = (b.map(|v| -v), -dot);
    }
    let (u, v) = if dot >= 0.9999 {
        (1.0 - f, f)
    } else {
        let angle = dot.acos();
        let sin = angle.sin();
        (((1.0 - f) * angle).sin() / sin, (f * angle).sin() / sin)
    };
    std::array::from_fn(|i| a[i] * u + b[i] * v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::open;

    #[test]
    fn emil_idle() {
        let bytes = open("chara/anim").read("00_00_111.MRB").unwrap().unwrap();
        let c = parse_clip(&bytes).unwrap();
        assert_eq!(c.keys.len(), c.bones.len() * c.times.len());
        assert!(c.bones.contains(&b"Bip01 Pelvis".to_vec()));
        for track in 0..c.bones.len() {
            let n = c.times.len();
            assert_eq!(c.sample(track, c.end() + 1.0), c.keys[track * n + n - 1]);
            for t in 0..=20 {
                let q = c.sample(track, c.end() * t as f32 / 20.0).rotation;
                let length = q.iter().map(|v| v * v).sum::<f32>();
                assert!((length - 1.0).abs() < 0.01, "{track} {t} {length}");
            }
        }
        for n in (0..bytes.len()).step_by(97) {
            assert!(parse_clip(&bytes[..n]).is_none());
        }
    }

    #[test]
    fn events_name_sounds() {
        let mut anim = open("chara/anim");
        let mut events = |name| {
            parse_clip(&anim.read(name).unwrap().unwrap())
                .unwrap()
                .events
        };
        let hit = b"SE 2761".to_vec();
        assert_eq!(events("00_00_137.MRB"), [(766.0, hit.clone())]);
        assert_eq!(
            events("01_00_137.MRB"),
            [(833.0, hit.clone()), (1469.0, hit)]
        );
        assert!(events("00_00_111.MRB").is_empty());
    }

    #[test]
    fn fade_leads_from_one_clip_to_the_next() {
        let mut anim = open("chara/anim");
        let mut clip = |name| parse_clip(&anim.read(name).unwrap().unwrap()).unwrap();
        let (idle, walk) = (clip("00_00_111.MRB"), clip("00_00_121.MRB"));
        let fade = idle.fade(500.0, &walk, 200.0).unwrap();
        assert_eq!((fade.end(), fade.bones.is_empty()), (200.0, false));
        for (track, name) in fade.bones.iter().enumerate() {
            let find = |c: &Clip| c.bones.iter().rposition(|b| b == name).unwrap();
            assert_eq!(fade.sample(track, 0.0), idle.sample(find(&idle), 500.0));
            assert_eq!(fade.sample(track, 200.0), walk.sample(find(&walk), 0.0));
        }
    }

    #[test]
    fn slerp_takes_the_short_way() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let (a, b) = ([0.0, 0.0, 0.0, 1.0], [0.0, half, 0.0, half]);
        let middle = [
            0.0,
            22.5f32.to_radians().sin(),
            0.0,
            22.5f32.to_radians().cos(),
        ];
        for b in [b, b.map(|v| -v)] {
            let q = slerp(a, b, 0.5);
            assert!(q.iter().zip(&middle).all(|(a, b)| (a - b).abs() < 1e-6));
        }
    }
}
