//! Letters in black and white, one pixel each, the way Windows makes them from a TrueType font: its outlines are moved
//! by the program that the font has for this, and then every pixel counts whose middle is inside. The client asks for
//! such letters (`GGO_BITMAP`, `0x994ea0`) where Meiryo is missing, and smooth ones without the program look nothing alike.
//!
//! The numbers and names are those of Apple's and Microsoft's "TrueType Reference Manual". Positions are in 64ths of a
//! pixel, directions in 16384ths.

type Point = [i32; 2];

/// A letter: where its left column is from the pen, how far its top row is above the base line, and its rows.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dots {
    pub left: i32,
    pub top: i32,
    pub rows: Vec<Vec<bool>>,
}

/// More steps than any program needs. A broken font must not hang the client.
const STEPS: usize = 1_000_000;
const NESTED: usize = 32;
const ONE: i32 = 0x4000;

fn round_div(a: i64, b: i64) -> i32 {
    let (sign, a, b) = (a.signum() * b.signum(), a.abs(), b.abs());
    if b == 0 {
        return i32::MAX;
    }
    (sign * ((a + b / 2) / b)) as i32
}

/// `a` times a number in 65536ths.
fn scaled(a: i32, scale: i32) -> i32 {
    round_div(i64::from(a) * i64::from(scale), 0x10000)
}

fn part(a: i32, direction: i32) -> i32 {
    dot([a, 0], [direction, 0])
}

fn dot(a: Point, direction: Point) -> i32 {
    let sum = i64::from(a[0]) * i64::from(direction[0]) + i64::from(a[1]) * i64::from(direction[1]);
    ((sum + 0x2000 + (sum >> 63)) >> 14) as i32
}

fn less(a: Point, b: Point) -> Point {
    [a[0].wrapping_sub(b[0]), a[1].wrapping_sub(b[1])]
}

fn unit(a: Point) -> Option<Point> {
    let (x, y) = (f64::from(a[0]), f64::from(a[1]));
    let length = x.hypot(y);
    let one = |n: f64| ((n / length * 65536.0).round() as i32) / 4;
    (length > 0.0).then(|| [one(x), one(y)])
}

/// The tables of a font file.
struct Tables {
    data: Vec<u8>,
    places: Vec<([u8; 4], usize, usize)>,
}

impl Tables {
    fn read(data: Vec<u8>) -> Option<Self> {
        let count = u16_at(&data, 4)?;
        let places = (0..usize::from(count)).map(|n| {
            let at = 12 + 16 * n;
            let name = data.get(at..at + 4)?.try_into().ok()?;
            let number = |at| Some(u32_at(&data, at)? as usize);
            Some((name, number(at + 8)?, number(at + 12)?))
        });
        let places = places.collect::<Option<_>>()?;
        Some(Self { data, places })
    }

    fn get(&self, name: &[u8; 4]) -> Option<&[u8]> {
        let (_, at, length) = self.places.iter().find(|(n, ..)| n == name)?;
        self.data.get(*at..at.checked_add(*length)?)
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes(bytes.try_into().ok()?))
}

fn i16_at(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from(u16_at(data, at)? as i16))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// Points before and after moving, and as they are in the font. Zone 0 is that of points the program makes up.
#[derive(Default, Clone)]
struct Zone {
    font: Vec<Point>,
    before: Vec<Point>,
    now: Vec<Point>,
    moved: Vec<[bool; 2]>,
    on: Vec<bool>,
    /// The last point of each contour.
    ends: Vec<usize>,
}

impl Zone {
    fn empty(points: usize) -> Self {
        Self {
            font: vec![[0; 2]; points],
            before: vec![[0; 2]; points],
            now: vec![[0; 2]; points],
            moved: vec![[false; 2]; points],
            on: vec![true; points],
            ends: Vec::new(),
        }
    }
}

#[derive(Clone, Copy)]
enum Rounding {
    Off,
    /// Period, phase and threshold.
    To(i32, i32, i32),
}

const GRID: Rounding = Rounding::To(64, 0, 32);

impl Rounding {
    fn of(self, a: i32) -> i32 {
        let Self::To(period, phase, threshold) = self else {
            return a;
        };
        let up = |a: i32| {
            let steps = (a.saturating_sub(phase).saturating_add(threshold)).div_euclid(period);
            let to = steps * period + phase;
            if to < 0 { phase } else { to }
        };
        if a >= 0 { up(a) } else { -up(-a) }
    }

    /// `grid` is 0x4000, or 0x2D41 for one turned by 45 degrees.
    fn unusual(grid: i32, how: i32) -> Self {
        let period = match how & 0xC0 {
            0 => grid / 2,
            0x80 => grid * 2,
            _ => grid,
        };
        let phase = period * ((how >> 4) & 3) / 4;
        let threshold = match how & 15 {
            0 => period - 1,
            n => (n - 4) * period / 8,
        };
        Self::To((period >> 8).max(1), phase >> 8, threshold >> 8)
    }
}

#[derive(Clone, Copy)]
struct State {
    /// Along which points are measured, moved, and measured where they were before.
    measure: Point,
    freedom: Point,
    measure_before: Point,
    points: [usize; 3],
    zones: [usize; 3],
    repeat: i32,
    rounding: Rounding,
    least: i32,
    cut_in: i32,
    single_cut_in: i32,
    single: i32,
    flips: bool,
    delta_base: i32,
    delta_shift: i32,
    control: i32,
    /// Whether thin parts that hit no middle of a pixel show, and by which rule.
    scan: bool,
    scan_rule: i32,
}

const START: State = State {
    measure: [ONE, 0],
    freedom: [ONE, 0],
    measure_before: [ONE, 0],
    points: [0; 3],
    zones: [1; 3],
    repeat: 1,
    rounding: GRID,
    least: 64,
    cut_in: 68,
    single_cut_in: 0,
    single: 0,
    flips: true,
    delta_base: 9,
    delta_shift: 3,
    control: 0,
    scan: false,
    scan_rule: 0,
};

/// Which program a piece of code is in, and where.
#[derive(Clone, Copy)]
struct Code<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Code<'a> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    /// Past the bytes that belong to an instruction.
    fn skip(&mut self, op: u8) -> Option<()> {
        self.at += match op {
            0x40 => usize::from(self.byte()?),
            0x41 => 2 * usize::from(self.byte()?),
            0xB0..=0xB7 => usize::from(op - 0xB0) + 1,
            0xB8..=0xBF => 2 * (usize::from(op - 0xB8) + 1),
            _ => 0,
        };
        Some(())
    }

    /// To behind the end of this `IF`, or behind its `ELSE`.
    fn pass(&mut self, stop_at_else: bool) -> Option<()> {
        let mut depth = 1;
        while depth > 0 {
            let op = self.byte()?;
            self.skip(op)?;
            match op {
                0x58 => depth += 1,
                0x59 => depth -= 1,
                0x1B if stop_at_else && depth == 1 => return Some(()),
                _ => {}
            }
        }
        Some(())
    }

    /// The body of a function, up to its end.
    fn body(&mut self) -> Option<Self> {
        let start = *self;
        loop {
            let op = self.byte()?;
            if op == 0x2D {
                return Some(start);
            }
            self.skip(op)?;
        }
    }
}

struct Machine<'a> {
    size: i32,
    /// Pixels of a unit of the font, in 64ths and 65536ths of them, and the same for [`Zone::font`].
    scale: i32,
    own: i32,
    functions: Vec<Option<Code<'a>>>,
    custom: Vec<Option<Code<'a>>>,
    stack: Vec<i32>,
    stored: Vec<i32>,
    values: Vec<i32>,
    zones: [Zone; 2],
    state: State,
    steps: usize,
}

impl<'a> Machine<'a> {
    fn pop(&mut self) -> Option<i32> {
        self.stack.pop()
    }

    fn index(&mut self) -> Option<usize> {
        usize::try_from(self.pop()?).ok()
    }

    /// A point of the zone that pointer `z` stands for.
    fn now(&self, z: usize, point: usize) -> Option<Point> {
        self.zones[self.state.zones[z]].now.get(point).copied()
    }

    fn before(&self, z: usize, point: usize) -> Option<Point> {
        self.zones[self.state.zones[z]].before.get(point).copied()
    }

    fn measured(&self, a: Point) -> i32 {
        dot(a, self.state.measure)
    }

    /// How far point `a` was from `b` before anything moved, exactly if both are of the letter.
    fn distance_before(&self, (z, a): (usize, usize), (y, b): (usize, usize)) -> Option<i32> {
        let along = self.state.measure_before;
        let zones = self.state.zones;
        if zones[z] == 0 || zones[y] == 0 {
            return Some(dot(less(self.before(z, a)?, self.before(y, b)?), along));
        }
        let font = &self.zones[1].font;
        let distance = dot(less(*font.get(a)?, *font.get(b)?), along);
        Some(scaled(distance, self.own))
    }

    /// How a point moves that has to be `by` further along the measure.
    fn way(&self, by: i32) -> Point {
        let State {
            measure, freedom, ..
        } = self.state;
        let along = i64::from(measure[0]) * i64::from(freedom[0])
            + i64::from(measure[1]) * i64::from(freedom[1]);
        let along = match along >> 14 {
            a if a.abs() < 0x400 => i64::from(ONE),
            a => a,
        };
        freedom.map(|f| round_div(i64::from(by) * i64::from(f), along))
    }

    fn shift(&mut self, z: usize, point: usize, by: Point, touch: bool) -> Option<()> {
        let freedom = self.state.freedom;
        let zone = &mut self.zones[self.state.zones[z]];
        for axis in 0..2 {
            if freedom[axis] != 0 {
                let at = &mut zone.now.get_mut(point)?[axis];
                *at = at.wrapping_add(by[axis]);
                zone.moved[point][axis] |= touch;
            }
        }
        Some(())
    }

    fn travel(&mut self, z: usize, point: usize, by: i32) -> Option<()> {
        self.shift(z, point, self.way(by), true)
    }

    /// Puts a point that the program makes up.
    fn make(&mut self, z: usize, point: usize, at: Point) -> Option<()> {
        let zone = &mut self.zones[0];
        if self.state.zones[z] == 0 {
            *zone.before.get_mut(point)? = at;
            zone.now[point] = at;
        }
        Some(())
    }

    fn near_single(&self, a: i32) -> i32 {
        let State {
            single,
            single_cut_in,
            ..
        } = self.state;
        if (a - single).abs() < single_cut_in {
            if a >= 0 { single } else { -single }
        } else {
            a
        }
    }

    fn at_least(&self, distance: i32, like: i32, on: bool) -> i32 {
        match (on, like >= 0) {
            (true, true) => distance.max(self.state.least),
            (true, false) => distance.min(-self.state.least),
            _ => distance,
        }
    }

    /// The points that an instruction is for, with [`State::repeat`].
    fn each(&mut self, mut f: impl FnMut(&mut Self, usize) -> Option<()>) -> Option<()> {
        for _ in 0..std::mem::replace(&mut self.state.repeat, 1) {
            let point = self.index()?;
            // A point that is not there is left out.
            f(self, point);
        }
        Some(())
    }

    /// Sets a direction from two points, or turns it by a quarter.
    fn line(&self, from: Option<Point>, to: Option<Point>, turned: bool) -> Option<Point> {
        let way = less(from?, to?);
        let way = if turned { [-way[1], way[0]] } else { way };
        Some(unit(way).unwrap_or([ONE, 0]))
    }

    fn deltas(&mut self, from: i32, values: bool) -> Option<()> {
        for _ in 0..self.pop()? {
            let (which, how) = (self.index()?, self.pop()?);
            let State {
                delta_base,
                delta_shift,
                ..
            } = self.state;
            if self.size == ((how >> 4) & 15) + from + delta_base {
                let steps = (how & 15) - 8;
                let steps = if steps >= 0 { steps + 1 } else { steps };
                let by = (steps * 64) >> delta_shift.clamp(0, 6);
                if values {
                    *self.values.get_mut(which)? += by;
                } else if which < self.zones[self.state.zones[0]].now.len() {
                    self.travel(0, which, by)?;
                }
            }
        }
        Some(())
    }

    fn run(&mut self, mut code: Code<'a>, depth: usize) -> Option<()> {
        if depth > NESTED {
            return None;
        }
        while code.at < code.bytes.len() {
            self.steps = self.steps.checked_sub(1)?;
            let op = code.byte()?;
            let bit = |n: u8| op >> n & 1 != 0;
            match op {
                0x00..=0x05 => {
                    let axis = if bit(0) { [ONE, 0] } else { [0, ONE] };
                    if op < 4 {
                        (self.state.measure, self.state.measure_before) = (axis, axis);
                    }
                    if !matches!(op, 2 | 3) {
                        self.state.freedom = axis;
                    }
                }
                0x06..=0x09 => {
                    let (b, a) = (self.index()?, self.index()?);
                    let way = self.line(self.now(1, a), self.now(2, b), bit(0))?;
                    if op < 8 {
                        (self.state.measure, self.state.measure_before) = (way, way);
                    } else {
                        self.state.freedom = way;
                    }
                }
                0x0A | 0x0B => {
                    let (y, x) = (self.pop()? as i16, self.pop()? as i16);
                    if let Some(way) = unit([x.into(), y.into()]) {
                        if op == 0x0A {
                            (self.state.measure, self.state.measure_before) = (way, way);
                        } else {
                            self.state.freedom = way;
                        }
                    }
                }
                0x0C | 0x0D => {
                    let way = match op {
                        0x0C => self.state.measure,
                        _ => self.state.freedom,
                    };
                    self.stack.extend(way);
                }
                0x0E => self.state.freedom = self.state.measure,
                0x0F => self.cross()?,
                0x10..=0x12 => self.state.points[usize::from(op - 0x10)] = self.index()?,
                0x13..=0x16 => {
                    let zone = self.index().filter(|&zone| zone < 2)?;
                    match op {
                        0x16 => self.state.zones = [zone; 3],
                        _ => self.state.zones[usize::from(op - 0x13)] = zone,
                    }
                }
                0x17 => self.state.repeat = self.pop()?.clamp(0, 0xFFFF),
                0x18 => self.state.rounding = GRID,
                0x19 => self.state.rounding = Rounding::To(64, 32, 32),
                0x1A => self.state.least = self.pop()?,
                0x1B => code.pass(false)?,
                0x1C => {
                    let by = self.pop()?;
                    code.at = jump(&code, by)?;
                }
                0x1D => self.state.cut_in = self.pop()?,
                0x1E => self.state.single_cut_in = self.pop()?,
                0x1F => self.state.single = scaled(self.pop()?, self.scale),
                0x20 => {
                    let top = *self.stack.last()?;
                    self.stack.push(top);
                }
                0x21 => {
                    self.pop()?;
                }
                0x22 => self.stack.clear(),
                0x23 => {
                    let n = self.stack.len();
                    self.stack.swap(n.checked_sub(2)?, n - 1);
                }
                0x24 => self.stack.push(self.stack.len() as i32),
                0x25 | 0x26 => {
                    let n = self.index()?;
                    let at = self.stack.len().checked_sub(n)?;
                    let value = *self.stack.get(at)?;
                    if op == 0x26 {
                        self.stack.remove(at);
                    }
                    self.stack.push(value);
                }
                0x27 => {
                    let (b, a) = (self.index()?, self.index()?);
                    let by = self.measured(less(self.now(0, b)?, self.now(1, a)?)) / 2;
                    self.travel(1, a, by)?;
                    self.travel(0, b, -by)?;
                }
                0x29 => {
                    let point = self.index()?;
                    let freedom = self.state.freedom;
                    let moved = self.zones[self.state.zones[0]].moved.get_mut(point)?;
                    for axis in 0..2 {
                        moved[axis] &= freedom[axis] == 0;
                    }
                }
                0x2A | 0x2B => {
                    let which = self.index()?;
                    let times = if op == 0x2A { self.pop()? } else { 1 };
                    let body = (*self.functions.get(which)?)?;
                    for _ in 0..times {
                        self.run(body, depth + 1)?;
                    }
                }
                0x2C | 0x89 => {
                    let which = self.index()?;
                    let body = code.body()?;
                    let list = match op {
                        0x2C => &mut self.functions,
                        _ => &mut self.custom,
                    };
                    *list.get_mut(which)? = Some(body);
                }
                0x2D => return Some(()),
                0x2E | 0x2F => {
                    let point = self.index()?;
                    let at = self.measured(self.now(0, point)?);
                    let to = if bit(0) {
                        self.state.rounding.of(at)
                    } else {
                        at
                    };
                    self.travel(0, point, to - at)?;
                    (self.state.points[0], self.state.points[1]) = (point, point);
                }
                0x30 | 0x31 => self.fill_in(usize::from(op == 0x30)),
                0x32 | 0x33 => {
                    let (_, _, by) = self.moved(bit(0))?;
                    self.each(|m, point| m.shift(2, point, by, true))?;
                }
                0x34 | 0x35 => {
                    let contour = self.index()?;
                    let (zone, point, by) = self.moved(bit(0))?;
                    let ends = &self.zones[self.state.zones[2]].ends;
                    let from = match contour {
                        0 => 0,
                        n => ends.get(n - 1)? + 1,
                    };
                    let to = *ends.get(contour)?;
                    for i in from..=to {
                        if (zone, point) != (self.state.zones[2], i) {
                            self.shift(2, i, by, true)?;
                        }
                    }
                }
                0x36 | 0x37 => {
                    self.pop()?;
                    let (zone, point, by) = self.moved(bit(0))?;
                    let to = &self.zones[self.state.zones[2]];
                    let count = match self.state.zones[2] {
                        0 => to.now.len(),
                        _ => to.ends.last().map_or(0, |end| end + 1),
                    };
                    for i in 0..count {
                        if (zone, point) != (self.state.zones[2], i) {
                            self.shift(2, i, by, false)?;
                        }
                    }
                }
                0x38 => {
                    let by = self.pop()?;
                    let by = self.state.freedom.map(|f| part(by, f));
                    self.each(|m, point| m.shift(2, point, by, true))?;
                }
                0x39 => self.between()?,
                0x3A | 0x3B => {
                    let (to, point) = (self.pop()?, self.index()?);
                    let from = self.state.points[0];
                    if self.state.zones[1] == 0 {
                        let ([x, y], way) = (self.before(0, from)?, self.way(to));
                        self.make(1, point, [x + way[0], y + way[1]])?;
                    }
                    self.place(point, to, bit(0))?;
                }
                0x3C => {
                    let to = self.state.points[0];
                    self.each(|m, point| {
                        let by = m.measured(less(m.now(1, point)?, m.now(0, to)?));
                        m.travel(1, point, -by)
                    })?;
                }
                0x3D => self.state.rounding = Rounding::To(32, 0, 16),
                0x3E | 0x3F => {
                    let (value, point) = (self.index()?, self.index()?);
                    let mut to = *self.values.get(value)?;
                    self.make(0, point, self.state.freedom.map(|f| part(to, f)))?;
                    let at = self.measured(self.now(0, point)?);
                    if bit(0) {
                        if (to - at).abs() > self.state.cut_in {
                            to = at;
                        }
                        to = self.state.rounding.of(to);
                    }
                    self.travel(0, point, to - at)?;
                    (self.state.points[0], self.state.points[1]) = (point, point);
                }
                0x40 | 0x41 | 0xB0..=0xBF => {
                    let (count, words) = match op {
                        0x40 | 0x41 => (code.byte()?, op == 0x41),
                        0xB0..=0xB7 => (op - 0xAF, false),
                        _ => (op - 0xB7, true),
                    };
                    for _ in 0..count {
                        let high = i32::from(code.byte()?);
                        self.stack.push(match words {
                            true => (high << 8 | i32::from(code.byte()?)) as i16 as i32,
                            false => high,
                        });
                    }
                }
                0x42 => {
                    let (value, at) = (self.pop()?, self.index()?);
                    *self.stored.get_mut(at)? = value;
                }
                0x43 => {
                    let at = self.index()?;
                    self.stack.push(*self.stored.get(at)?);
                }
                0x44 | 0x70 => {
                    let (value, at) = (self.pop()?, self.index()?);
                    *self.values.get_mut(at)? = match op {
                        0x44 => value,
                        _ => scaled(value, self.scale),
                    };
                }
                0x45 => {
                    let at = self.index()?;
                    self.stack.push(*self.values.get(at)?);
                }
                0x46 | 0x47 => {
                    let point = self.index()?;
                    let at = match bit(0) {
                        true => dot(self.before(2, point)?, self.state.measure_before),
                        false => self.measured(self.now(2, point)?),
                    };
                    self.stack.push(at);
                }
                0x48 => {
                    let (to, point) = (self.pop()?, self.index()?);
                    let at = self.measured(self.now(2, point)?);
                    self.travel(2, point, to - at)?;
                    self.make(2, point, self.now(2, point)?)?;
                }
                0x49 | 0x4A => {
                    let (a, b) = (self.index()?, self.index()?);
                    let distance = match bit(0) {
                        true => self.measured(less(self.now(0, b)?, self.now(1, a)?)),
                        false => self.distance_before((0, b), (1, a))?,
                    };
                    self.stack.push(distance);
                }
                0x4B | 0x4C => self.stack.push(self.size),
                0x4D | 0x4E => self.state.flips = op == 0x4D,
                0x4F => {}
                0x50..=0x55 | 0x5A | 0x5B | 0x60..=0x63 | 0x8B | 0x8C => {
                    let (b, a) = (self.pop()?, self.pop()?);
                    self.stack.push(match op {
                        0x50 => (a < b).into(),
                        0x51 => (a <= b).into(),
                        0x52 => (a > b).into(),
                        0x53 => (a >= b).into(),
                        0x54 => (a == b).into(),
                        0x55 => (a != b).into(),
                        0x5A => (a != 0 && b != 0).into(),
                        0x5B => (a != 0 || b != 0).into(),
                        0x60 => a.wrapping_add(b),
                        0x61 => a.wrapping_sub(b),
                        0x62 if b == 0 => return None,
                        0x62 => (i64::from(a) * 64 / i64::from(b)) as i32,
                        0x63 => round_div(i64::from(a) * i64::from(b), 64),
                        0x8B => a.max(b),
                        _ => a.min(b),
                    });
                }
                0x56 | 0x57 | 0x5C | 0x64..=0x67 | 0x68..=0x6F => {
                    let a = self.pop()?;
                    let rounded = |m: &Self| m.state.rounding.of(a);
                    self.stack.push(match op {
                        0x56 => (rounded(self) & 127 == 64).into(),
                        0x57 => (rounded(self) & 127 == 0).into(),
                        0x5C => (a == 0).into(),
                        0x64 => a.wrapping_abs(),
                        0x65 => a.wrapping_neg(),
                        0x66 => a & !63,
                        0x67 => a.wrapping_add(63) & !63,
                        0x68..=0x6B => rounded(self),
                        _ => a,
                    });
                }
                0x58 => {
                    if self.pop()? == 0 {
                        code.pass(true)?;
                    }
                }
                0x59 => {}
                0x5D => self.deltas(0, false)?,
                0x5E => self.state.delta_base = self.pop()?,
                0x5F => self.state.delta_shift = self.pop()?,
                0x71 | 0x72 => self.deltas(16 * i32::from(op - 0x70), false)?,
                0x73..=0x75 => self.deltas(16 * i32::from(op - 0x73), true)?,
                0x76 | 0x77 => {
                    let grid = if op == 0x76 { 0x4000 } else { 0x2D41 };
                    self.state.rounding = Rounding::unusual(grid, self.pop()?);
                }
                0x78 | 0x79 => {
                    let (on, by) = (self.pop()? != 0, self.pop()?);
                    if on == (op == 0x78) {
                        code.at = jump(&code, by)?;
                    }
                }
                0x7A => self.state.rounding = Rounding::Off,
                0x7C => self.state.rounding = Rounding::To(64, 0, 63),
                0x7D => self.state.rounding = Rounding::To(64, 0, 0),
                0x7E | 0x7F => {
                    self.pop()?;
                }
                0x80 => self.each(|m, point| {
                    let on = m.zones[1].on.get_mut(point)?;
                    *on = !*on;
                    Some(())
                })?,
                0x81 | 0x82 => {
                    let (to, from) = (self.index()?, self.index()?);
                    self.zones[1].on.get_mut(from..=to)?.fill(op == 0x81);
                }
                0x85 => {
                    let how = self.pop()?;
                    let up_to = how & 0xFF;
                    if up_to == 0xFF || how & 0x100 != 0 && self.size <= up_to {
                        self.state.scan = true;
                    } else if up_to == 0 || how & 0x800 != 0 && self.size > up_to {
                        self.state.scan = false;
                    }
                }
                0x86 | 0x87 => {
                    let (b, a) = (self.index()?, self.index()?);
                    let turned = bit(0);
                    let before = self.line(self.before(1, a), self.before(2, b), turned)?;
                    self.state.measure_before = before;
                    self.state.measure = self.line(self.now(1, a), self.now(2, b), turned)?;
                }
                0x88 => {
                    // The version is the one before smooth letters, and nothing is turned, stretched or smooth.
                    let what = self.pop()?;
                    self.stack.push(if what & 1 != 0 { 35 } else { 0 });
                }
                0x8A => {
                    let n = self.stack.len().checked_sub(3)?;
                    self.stack[n..].rotate_left(1);
                }
                0x8D => self.state.scan_rule = self.pop()?,
                0x8E => {
                    let (which, value) = (self.pop()?, self.pop()?);
                    if let 1 | 2 = which {
                        let on = if value == 0 { 0 } else { which };
                        self.state.control = self.state.control & !which | on;
                    }
                }
                0xC0..=0xDF => {
                    let (point, from) = (self.index()?, self.state.points[0]);
                    let before = self.near_single(self.distance_before((1, point), (0, from))?);
                    let to = match bit(2) {
                        true => self.state.rounding.of(before),
                        false => before,
                    };
                    let to = self.at_least(to, before, bit(3));
                    self.place(point, to, bit(4))?;
                }
                0xE0..=0xFF => {
                    let (value, point) = (self.pop()?, self.index()?);
                    let from = self.state.points[0];
                    let mut to = match value {
                        -1 => 0,
                        n => *self.values.get(usize::try_from(n).ok()?)?,
                    };
                    to = self.near_single(to);
                    if self.state.zones[1] == 0 {
                        let [x, y] = self.before(0, from)?;
                        let [dx, dy] = self.state.freedom.map(|f| part(to, f));
                        self.make(1, point, [x + dx, y + dy])?;
                    }
                    let way = less(self.before(1, point)?, self.before(0, from)?);
                    let before = dot(way, self.state.measure_before);
                    if self.state.flips && (before ^ to) < 0 {
                        to = -to;
                    }
                    if bit(2) {
                        let same = self.state.zones[0] == self.state.zones[1];
                        if same && (to - before).abs() > self.state.cut_in {
                            to = before;
                        }
                        to = self.state.rounding.of(to);
                    }
                    let to = self.at_least(to, before, bit(3));
                    self.place(point, to, bit(4))?;
                }
                _ => {
                    let body = (*self.custom.get(usize::from(op))?)?;
                    self.run(body, depth + 1)?;
                }
            }
        }
        Some(())
    }

    /// Moves a point until it is `to` from the first reference point.
    fn place(&mut self, point: usize, to: i32, next: bool) -> Option<()> {
        let from = self.state.points[0];
        let at = self.measured(less(self.now(1, point)?, self.now(0, from)?));
        self.travel(1, point, to - at)?;
        self.state.points[1] = from;
        self.state.points[2] = point;
        if next {
            self.state.points[0] = point;
        }
        Some(())
    }

    /// The reference point of a shift: its zone, itself, and how far it has moved.
    fn moved(&self, first: bool) -> Option<(usize, usize, Point)> {
        let (z, point) = match first {
            true => (0, self.state.points[1]),
            false => (1, self.state.points[2]),
        };
        let by = self.measured(less(self.now(z, point)?, self.before(z, point)?));
        Some((self.state.zones[z], point, self.way(by)))
    }

    /// Puts a point where two lines meet.
    fn cross(&mut self) -> Option<()> {
        let (b1, b0) = (self.index()?, self.index()?);
        let (a1, a0) = (self.index()?, self.index()?);
        let point = self.index()?;
        let (a0, a1) = (self.now(1, a0)?, self.now(1, a1)?);
        let (b0, b1) = (self.now(0, b0)?, self.now(0, b1)?);
        let (a, b, d) = (less(a1, a0), less(b1, b0), less(b0, a0));
        let area = |p: Point, q: Point| {
            i64::from(p[0]) * i64::from(q[1]) - i64::from(p[1]) * i64::from(q[0])
        };
        let along = i64::from(a[0]) * i64::from(b[0]) + i64::from(a[1]) * i64::from(b[1]);
        let (whole, piece) = (area(a, b), area(d, b));
        let to = if 19 * whole.abs() > along.abs() {
            [0, 1].map(|i| {
                a0[i]
                    + round_div(
                        i64::from(round_div(piece * 0x4000, whole)) * i64::from(a[i]),
                        0x4000,
                    )
            })
        } else {
            // Nearly beside each other: the middle of all four.
            [0, 1].map(|i| (a0[i] + a1[i] + b0[i] + b1[i]) / 4)
        };
        let zone = &mut self.zones[self.state.zones[2]];
        *zone.now.get_mut(point)? = to;
        zone.moved[point] = [true; 2];
        Some(())
    }

    /// Points between two others keep their share of the way.
    fn between(&mut self) -> Option<()> {
        let [_, one, two] = self.state.points;
        let zones = self.state.zones;
        let made = zones.contains(&0);
        let along = self.state.measure_before;
        let old = |m: &Self, z: usize, point: usize| {
            let zone = &m.zones[zones[z]];
            let from = if made { &zone.before } else { &zone.font };
            from.get(point).copied()
        };
        let (base, start) = (old(self, 0, one)?, self.now(0, one)?);
        let all = dot(less(old(self, 1, two)?, base), along);
        let now = self.measured(less(self.now(1, two)?, start));
        self.each(|m, point| {
            let was = dot(less(old(m, 2, point)?, base), along);
            let at = m.measured(less(m.now(2, point)?, start));
            let to = match (all, made) {
                (0, true) => was,
                (0, false) => scaled(was, m.own),
                _ => round_div(i64::from(was) * i64::from(now), all.into()),
            };
            m.travel(2, point, to - at)
        })
    }

    /// The points that were not moved follow their neighbours.
    fn fill_in(&mut self, axis: usize) {
        // 0x30 is for up and down.
        let zone = &mut self.zones[1];
        let mut first = 0;
        for end in zone.ends.clone() {
            let points: Vec<usize> = (first..=end).collect();
            first = end + 1;
            let fixed: Vec<usize> = (0..points.len())
                .filter(|&i| zone.moved[points[i]][axis])
                .collect();
            for (n, &a) in fixed.iter().enumerate() {
                let b = fixed[(n + 1) % fixed.len()];
                let count = (b + points.len() - a - 1) % points.len();
                let gap = (1..=count).map(|k| points[(a + k) % points.len()]);
                follow(zone, axis, gap, points[a], points[b]);
            }
        }
    }
}

fn follow(
    zone: &mut Zone,
    axis: usize,
    gap: impl Iterator<Item = usize>,
    mut a: usize,
    mut b: usize,
) {
    if zone.font[a][axis] > zone.font[b][axis] {
        (a, b) = (b, a);
    }
    let of = |points: &[Point]| (points[a][axis], points[b][axis]);
    let ((font_a, font_b), (old_a, old_b), (new_a, new_b)) =
        (of(&zone.font), of(&zone.before), of(&zone.now));
    for i in gap {
        let old = zone.before[i][axis];
        zone.now[i][axis] = if old <= old_a {
            old + new_a - old_a
        } else if old >= old_b {
            old + new_b - old_b
        } else if new_a == new_b || font_a == font_b {
            new_a
        } else {
            let share = round_div(i64::from(new_b - new_a) * 0x10000, (font_b - font_a).into());
            new_a + scaled(zone.font[i][axis] - font_a, share)
        };
    }
}

/// Counted from the instruction itself.
fn jump(code: &Code, by: i32) -> Option<usize> {
    let to = (code.at - 1).checked_add_signed(isize::try_from(by).ok()?);
    to.filter(|_| by != 0)
}

/// A font at one size.
pub struct Face {
    tables: Tables,
    size: i32,
    scale: i32,
    /// Of the em square.
    units: i32,
    /// Bytes for the place of a letter: 2 or 4.
    long: bool,
    advances: usize,
    /// What the program of the font leaves behind for all letters.
    ready: Option<(State, Vec<i32>, Vec<i32>, Zone)>,
}

impl Face {
    /// `size` is the height of the em square in pixels.
    pub fn open(data: Vec<u8>, size: i32) -> Option<Self> {
        let tables = Tables::read(data)?;
        let head = tables.get(b"head")?;
        let units = i32::from(u16_at(head, 18)?).max(1);
        let long = i16_at(head, 50)? != 0;
        let advances = u16_at(tables.get(b"hhea")?, 34)?.into();
        let mut face = Self {
            size,
            scale: round_div(i64::from(size) * 64 * 0x10000, units.into()),
            units,
            long,
            advances,
            ready: None,
            tables,
        };
        face.ready = face.prepare();
        Some(face)
    }

    /// Ascent and descent in pixels as Windows has them: from the table for exactly this, or rounded.
    pub fn heights(&self) -> Option<(i32, i32)> {
        let listed = || {
            let table = self.tables.get(b"VDMX")?;
            let ratios = usize::from(u16_at(table, 4)?);
            // The first one is for pixels as wide as they are high, in the fonts that have this.
            let group = usize::from(u16_at(table, 6 + 4 * ratios)?);
            let count = usize::from(u16_at(table, group)?);
            let row = |n: usize| group + 4 + 6 * n;
            let row = (0..count)
                .map(row)
                .find(|&at| u16_at(table, at).map(i32::from) == Some(self.size))?;
            Some((i16_at(table, row + 2)?, -i16_at(table, row + 4)?))
        };
        listed().or_else(|| {
            let table = self.tables.get(b"OS/2")?;
            let of = |at| {
                Some(round_div(
                    i64::from(u16_at(table, at)?) * i64::from(self.size),
                    self.units.into(),
                ))
            };
            Some((of(74)?, of(76)?))
        })
    }

    fn machine(&self) -> Option<Machine<'_>> {
        let most = self.tables.get(b"maxp")?;
        let count = |at| Some(usize::from(u16_at(most, at)?));
        let values = self.tables.get(b"cvt ").unwrap_or_default();
        let values = values
            .chunks_exact(2)
            .map(|b| i16::from_be_bytes([b[0], b[1]]));
        Some(Machine {
            size: self.size,
            scale: self.scale,
            own: self.scale,
            functions: vec![None; count(20)?],
            custom: vec![None; 256],
            stack: Vec::new(),
            stored: vec![0; count(18)?],
            values: values.map(|v| scaled(v.into(), self.scale)).collect(),
            zones: [Zone::empty(count(16)?), Zone::default()],
            state: START,
            steps: STEPS,
        })
    }

    fn code(&self, name: &[u8; 4]) -> Code<'_> {
        Code {
            bytes: self.tables.get(name).unwrap_or_default(),
            at: 0,
        }
    }

    /// Runs the program that makes the font fit for this size.
    fn prepare(&self) -> Option<(State, Vec<i32>, Vec<i32>, Zone)> {
        let mut machine = self.machine()?;
        machine.run(self.code(b"fpgm"), 0)?;
        machine.stack.clear();
        machine.state = START;
        machine.run(self.code(b"prep"), 0)?;
        let mut state = machine.state;
        if state.control & 2 != 0 {
            state = State {
                control: state.control,
                ..START
            };
        }
        let kept = State {
            measure: START.measure,
            freedom: START.freedom,
            measure_before: START.measure_before,
            points: START.points,
            zones: START.zones,
            repeat: 1,
            ..state
        };
        let [made, _] = machine.zones;
        Some((kept, machine.stored, machine.values, made))
    }

    fn outline(&self, glyph: u16) -> Option<&[u8]> {
        let places = self.tables.get(b"loca")?;
        let at = |n: usize| match self.long {
            true => u32_at(places, 4 * n).map(|at| at as usize),
            false => u16_at(places, 2 * n).map(|at| 2 * usize::from(at)),
        };
        let n = usize::from(glyph);
        self.tables.get(b"glyf")?.get(at(n)?..at(n + 1)?)
    }

    /// Where the pen starts and ends, in units of the font. `left` is the least x of the outline.
    fn pens(&self, glyph: u16, left: i32) -> Option<[Point; 4]> {
        let table = self.tables.get(b"hmtx")?;
        let (n, last) = (usize::from(glyph), self.advances.checked_sub(1)?);
        let advance = i32::from(u16_at(table, 4 * n.min(last))?);
        let before = match n <= last {
            true => i16_at(table, 4 * n + 2)?,
            false => i16_at(table, 4 * self.advances + 2 * (n - self.advances))?,
        };
        let start = left - before;
        // TODO: the two for writing from top to bottom are at 0, no font used here moves anything by them.
        Some([[start, 0], [start + advance, 0], [0; 2], [0; 2]])
    }

    /// The points of a letter after its program has moved them, the last four are the pens, and the machine's state.
    fn load(&self, glyph: u16, depth: usize) -> Option<(Zone, State)> {
        let data = self.outline(glyph)?;
        let state = self.ready.as_ref().map_or(START, |ready| ready.0);
        if data.is_empty() || depth > 5 {
            return None;
        }
        let pens = self.pens(glyph, i16_at(data, 2)?)?;
        let contours = i16_at(data, 0)?;
        let Ok(contours) = usize::try_from(contours) else {
            return self.compose(data, pens, depth);
        };
        let (mut zone, program) = simple(data, contours)?;
        for pen in pens {
            zone.font.push(pen);
            zone.on.push(true);
        }
        zone.before = zone
            .font
            .iter()
            .map(|p| p.map(|n| scaled(n, self.scale)))
            .collect();
        Some(
            self.hinted(zone.clone(), program, self.scale)
                .unwrap_or_else(|| {
                    zone.now.clone_from(&zone.before);
                    (zone, state)
                }),
        )
    }

    /// Runs a letter's own program. `scale` is that of [`Zone::font`].
    fn hinted(&self, mut zone: Zone, program: &[u8], scale: i32) -> Option<(Zone, State)> {
        let (state, stored, values, made) = self.ready.as_ref()?;
        zone.now.clone_from(&zone.before);
        zone.moved = vec![[false; 2]; zone.now.len()];
        let pens = zone.now.len() - 4;
        for pen in &mut zone.now[pens..] {
            *pen = pen.map(|n| GRID.of(n));
        }
        if program.is_empty() || state.control & 1 != 0 {
            return Some((zone, *state));
        }
        let mut machine = self.machine()?;
        machine.run(self.code(b"fpgm"), 0)?;
        machine.stack.clear();
        (machine.state, machine.own) = (*state, scale);
        (machine.stored, machine.values) = (stored.clone(), values.clone());
        machine.zones = [made.clone(), zone];
        let code = Code {
            bytes: program,
            at: 0,
        };
        machine.run(code, 0)?;
        let [_, zone] = machine.zones;
        Some((zone, machine.state))
    }

    /// A letter that is made of others.
    fn compose(&self, data: &[u8], mut pens: [Point; 4], depth: usize) -> Option<(Zone, State)> {
        let (mut all, mut at) = (Zone::default(), 10);
        let mut state;
        pens = pens.map(|p| p.map(|n| scaled(n, self.scale)));
        let mut flags;
        loop {
            flags = u16_at(data, at)?;
            let glyph = u16_at(data, at + 2)?;
            at += 4;
            let (x, y) = match flags & 1 {
                0 => {
                    let bytes = data.get(at..at + 2)?;
                    (i32::from(bytes[0] as i8), i32::from(bytes[1] as i8))
                }
                _ => (i16_at(data, at)?, i16_at(data, at + 2)?),
            };
            at += if flags & 1 != 0 { 4 } else { 2 };
            let mut turn = [ONE, 0, 0, ONE];
            let places: &[&[usize]] = match () {
                _ if flags & 0x08 != 0 => &[&[0, 3]],
                _ if flags & 0x40 != 0 => &[&[0], &[3]],
                _ if flags & 0x80 != 0 => &[&[0], &[1], &[2], &[3]],
                _ => &[],
            };
            for places in places {
                let value = i16_at(data, at)?;
                places.iter().for_each(|&i| turn[i] = value);
                at += 2;
            }
            let (mut part, its) = self.load(glyph, depth + 1)?;
            state = its;
            let count = part.now.len() - 4;
            let own: Vec<Point> = part.now.drain(count..).collect();
            if flags & 0x200 != 0 {
                pens = [own[0], own[1], own[2], own[3]];
            }
            let mut by = [scaled(x, self.scale), scaled(y, self.scale)];
            if flags & 4 != 0 {
                by = by.map(|n| GRID.of(n));
            }
            if flags & 2 == 0 {
                // Two points that lie on each other.
                let on = all.now.get(usize::try_from(x).ok()?)?;
                by = less(*on, *part.now.get(usize::try_from(y).ok()?)?);
            }
            let first = all.now.len();
            all.now.extend(part.now.iter().map(|&p| {
                let [x, y] = [dot(p, [turn[0], turn[2]]), dot(p, [turn[1], turn[3]])];
                [x + by[0], y + by[1]]
            }));
            all.on.extend(&part.on[..count]);
            all.ends.extend(part.ends.iter().map(|end| end + first));
            if flags & 0x20 == 0 {
                break;
            }
        }
        all.now.extend(pens);
        all.on.extend([true; 4]);
        let program = match flags & 0x100 {
            0 => &[],
            _ => data.get(at + 2..at + 2 + usize::from(u16_at(data, at)?))?,
        };
        (all.font, all.before) = (all.now.clone(), all.now.clone());
        // Here the points are in pixels already.
        let done = self.hinted(all.clone(), program, 0x10000);
        Some(done.unwrap_or((all, state)))
    }

    /// None if there is nothing to see.
    pub fn dots(&self, glyph: u16) -> Option<Dots> {
        let (zone, state) = self.load(glyph, 0)?;
        let start = zone.now[zone.now.len() - 4][0];
        let mut chains = Vec::new();
        let mut first = 0;
        for &end in &zone.ends {
            let line = flat(&zone, first..end + 1, start);
            chains.push(line);
            first = end + 1;
        }
        let rule = if state.scan { state.scan_rule } else { 2 };
        paint(&chains, rule)
    }
}

/// A letter of one piece: its points in units of the font, and its program.
fn simple(data: &[u8], contours: usize) -> Option<(Zone, &[u8])> {
    let ends = (0..contours).map(|n| Some(usize::from(u16_at(data, 10 + 2 * n)?)));
    let ends: Vec<usize> = ends.collect::<Option<_>>()?;
    if !ends.is_sorted() {
        return None;
    }
    let count = ends.last()? + 1;
    let mut at = 10 + 2 * contours;
    let length = usize::from(u16_at(data, at)?);
    let program = data.get(at + 2..at + 2 + length)?;
    at += 2 + length;
    let mut flags = Vec::new();
    while flags.len() < count {
        let flag = *data.get(at)?;
        at += 1;
        let mut times = 1;
        if flag & 8 != 0 {
            times += usize::from(*data.get(at)?);
            at += 1;
        }
        flags.extend(std::iter::repeat_n(flag, times));
    }
    flags.truncate(count);
    let mut font = vec![[0; 2]; count];
    for (axis, short, same) in [(0, 2, 16), (1, 4, 32)] {
        let mut value = 0;
        for (flag, point) in flags.iter().zip(&mut font) {
            if flag & short != 0 {
                let by = i32::from(*data.get(at)?);
                value += if flag & same != 0 { by } else { -by };
                at += 1;
            } else if flag & same == 0 {
                value += i16_at(data, at)?;
                at += 2;
            }
            point[axis] = value;
        }
    }
    let on = flags.iter().map(|flag| flag & 1 != 0).collect();
    let zone = Zone {
        font,
        on,
        ends,
        ..Default::default()
    };
    Some((zone, program))
}

/// A contour with its curves as short lines, in pixels.
fn flat(zone: &Zone, points: std::ops::Range<usize>, start: i32) -> Vec<[f64; 2]> {
    let at = |i: usize| {
        let [x, y] = zone.now[i];
        [f64::from(x - start) / 64.0, f64::from(y) / 64.0]
    };
    let middle = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // With the points that are left out between two beside the line.
    let mut full = Vec::new();
    for i in points.clone() {
        let next = if i + 1 < points.end {
            i + 1
        } else {
            points.start
        };
        full.push((at(i), zone.on[i]));
        if !zone.on[i] && !zone.on[next] {
            full.push((middle(at(i), at(next)), true));
        }
    }
    let Some(first) = full.iter().position(|p| p.1) else {
        return Vec::new();
    };
    full.rotate_left(first);
    let mut line = Vec::new();
    for (i, &(p, on)) in full.iter().enumerate() {
        if on {
            line.push(p);
            continue;
        }
        let (a, b) = (full[i - 1].0, full[(i + 1) % full.len()].0);
        const PARTS: i32 = 64;
        line.extend((1..PARTS).map(|n| {
            let t = f64::from(n) / f64::from(PARTS);
            let q = |i: usize| (1.0 - t).powi(2) * a[i] + 2.0 * t * (1.0 - t) * p[i] + t * t * b[i];
            [q(0), q(1)]
        }));
    }
    line
}

/// A part of a contour that only goes up or only down.
struct Side {
    up: bool,
    /// From the lowest point.
    line: Vec<[f64; 2]>,
    /// The one that follows on the contour.
    next: usize,
}

impl Side {
    /// The rows whose middle it passes.
    fn rows(&self) -> std::ops::Range<i32> {
        let end = |p: Option<&[f64; 2]>| p.map_or(0, |p| (p[1] - 0.5).ceil() as i32);
        end(self.line.first())..end(self.line.last())
    }

    fn at(&self, row: i32) -> f64 {
        let y = f64::from(row) + 0.5;
        let i = self.line.partition_point(|p| p[1] <= y);
        let [a, b] = [i.max(1) - 1, i.min(self.line.len() - 1)].map(|i| self.line[i]);
        if a[1] == b[1] {
            return a[0];
        }
        a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    }
}

fn sides(contours: &[Vec<[f64; 2]>]) -> Vec<Side> {
    let mut sides: Vec<Side> = Vec::new();
    for contour in contours {
        let first = sides.len();
        let n = contour.len();
        let way = |i: usize| {
            let (a, b) = (contour[i % n], contour[(i + 1) % n]);
            b[1].partial_cmp(&a[1])
                .filter(|o| o.is_ne())
                .map(|o| o.is_gt())
        };
        // Starts where the way changes.
        let mut ways = (0..n).filter_map(|i| way(i).map(|up| (i, up)));
        let Some((_, one)) = ways.next() else {
            continue;
        };
        let Some((turn, _)) = ways.find(|w| w.1 != one) else {
            continue;
        };
        let mut up = None;
        for i in turn..turn + n {
            let Some(now) = way(i) else {
                continue;
            };
            if up != Some(now) {
                up = Some(now);
                sides.push(Side {
                    up: now,
                    line: Vec::new(),
                    next: sides.len() + 1,
                });
            }
            if let Some(side) = sides.last_mut() {
                // Twice at one height behind a level part.
                side.line.extend([contour[i % n], contour[(i + 1) % n]]);
            }
        }
        if let Some(last) = sides.last_mut() {
            last.next = first;
        }
        for side in &mut sides[first..] {
            if !side.up {
                side.line.reverse();
            }
        }
    }
    sides
}

/// Fills the pixels whose middle is inside. `rule` is for parts so thin that they hit none: the least one in any case
/// (0 and 4) or not at an end (1 and 5), at the right of them (0 and 1) or where most of it is (4 and 5).
fn paint(contours: &[Vec<[f64; 2]>], rule: i32) -> Option<Dots> {
    let points = || contours.iter().flatten();
    let edge = |i: usize| {
        let least = points().map(|p| p[i]).fold(f64::INFINITY, f64::min);
        let most = points().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max);
        (least.is_finite() && most - least < 256.0).then_some((least, most))
    };
    let ((left, right), (bottom, top)) = (edge(0)?, edge(1)?);
    // Only as far as middles are inside, but never nothing.
    let range = |from: f64, to: f64| {
        let (a, b) = ((from - 0.5).ceil() as i32, (to - 0.5).floor() as i32);
        if a <= b {
            a..b + 1
        } else {
            let at = ((from + to) / 2.0).floor() as i32;
            at..at + 1
        }
    };
    let (columns, lines) = (range(left, right), range(bottom, top));
    let (width, height) = (columns.len(), lines.len());
    let mut rows = vec![vec![false; width]; height];
    sweep(
        contours,
        rule,
        &columns,
        |row, column, on| {
            let (y, x) = (lines.end - 1 - row, column - columns.start);
            let cell = rows
                .get_mut(usize::try_from(y).ok()?)?
                .get_mut(usize::try_from(x).ok()?)?;
            *cell |= on;
            Some(*cell)
        },
        true,
    );
    // The same on its side, but only for what is thin.
    let turned: Vec<Vec<[f64; 2]>> = contours
        .iter()
        .map(|line| line.iter().rev().map(|p| [p[1], p[0]]).collect())
        .collect();
    sweep(
        &turned,
        rule,
        &lines,
        |column, row, on| {
            let (y, x) = (lines.end - 1 - row, column - columns.start);
            let cell = rows
                .get_mut(usize::try_from(y).ok()?)?
                .get_mut(usize::try_from(x).ok()?)?;
            *cell |= on;
            Some(*cell)
        },
        false,
    );
    Some(Dots {
        left: columns.start,
        top: lines.end,
        rows,
    })
}

/// `cell` tells whether a pixel is on after turning it on if asked to.
fn sweep(
    contours: &[Vec<[f64; 2]>],
    rule: i32,
    within: &std::ops::Range<i32>,
    mut cell: impl FnMut(i32, i32, bool) -> Option<bool>,
    fill: bool,
) {
    let sides = sides(contours);
    let first = sides.iter().map(|s| s.rows().start).min().unwrap_or(0);
    let last = sides.iter().map(|s| s.rows().end).max().unwrap_or(0);
    for row in first..last {
        let hits = |up: bool| {
            let of = |i: &usize| sides[*i].up == up && sides[*i].rows().contains(&row);
            let mut hits: Vec<_> = (0..sides.len())
                .filter(of)
                .map(|i| (sides[i].at(row), i))
                .collect();
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            hits
        };
        let mut thin = Vec::new();
        for ((a, one), (b, two)) in hits(true).into_iter().zip(hits(false)) {
            let (x0, x1) = (a.min(b), a.max(b));
            let (from, to) = ((x0 - 0.5).ceil() as i32, (x1 - 0.5).floor() as i32);
            if from > to {
                thin.push((x0, x1, one, two));
            } else if fill {
                (from..=to).for_each(|x| _ = cell(row, x, true));
            }
        }
        for (x0, x1, one, two) in thin {
            if !matches!(rule, 0 | 1 | 4 | 5) {
                continue;
            }
            // At the end of something thin, unless it is round and reaches far enough.
            let end = |side: &Side, top: bool| {
                let y = match top {
                    true => side.line.last(),
                    false => side.line.first(),
                };
                let y = y.map_or(0.0, |p| p[1]) - 0.5;
                let over = match top {
                    true => y - y.floor(),
                    false => y.ceil() - y,
                };
                over >= 0.5 && x1 - x0 >= 0.5
            };
            let side = &sides[one];
            let ends = side.next == two && row + 1 == side.rows().end && !end(side, true)
                || sides[two].next == one && row == side.rows().start && !end(side, false);
            if rule & 1 != 0 && ends {
                continue;
            }
            let (before, after) = ((x1 - 0.5).floor() as i32, (x0 - 0.5).ceil() as i32);
            let mut at = match rule {
                0 | 1 => before,
                _ => ((x0 + x1) / 2.0 - 1.0 / 128.0).floor() as i32,
            };
            if at < within.start {
                at = after;
            } else if at >= within.end {
                at = before;
            }
            let other = if at == after { before } else { after };
            if cell(row, other, false) != Some(true) {
                cell(row, at, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against what the client shows on a Mac, where this font comes with the system.
    #[test]
    fn letters_are_those_of_the_client() {
        let Ok(data) = std::fs::read("/System/Library/Fonts/Supplemental/Arial.ttf") else {
            eprintln!("dilewati: Arial tidak ada");
            return;
        };
        let font = ab_glyph::FontVec::try_from_vec(data.clone()).unwrap();
        let dots = |size, c| {
            let face = Face::open(data.clone(), size).unwrap();
            let Dots { left, top, rows } = face.dots(ab_glyph::Font::glyph_id(&font, c).0).unwrap();
            let row = |row: Vec<bool>| row.iter().map(|&on| if on { '#' } else { '.' }).collect();
            (
                left,
                top,
                rows.into_iter().map(row).collect::<Vec<String>>(),
            )
        };
        assert_eq!(
            Face::open(data.clone(), 12).unwrap().heights(),
            Some((12, 3))
        );
        assert_eq!(
            Face::open(data.clone(), 14).unwrap().heights(),
            Some((13, 3))
        );
        let t = [
            ".#.", ".#.", "###", ".#.", ".#.", ".#.", ".#.", ".#.", ".##",
        ];
        assert_eq!(dots(12, 't'), (0, 9, t.map(String::from).to_vec()));
        let k = [
            "#....", "#....", "#...#", "#..#.", "#.#..", "###..", "#..#.", "#..#.", "#...#",
        ];
        assert_eq!(dots(12, 'k'), (1, 9, k.map(String::from).to_vec()));
    }

    #[test]
    fn broken_fonts_do_no_harm() {
        assert!(Face::open(Vec::new(), 12).is_none());
        assert!(Face::open(vec![0xFF; 400], 12).is_none());
        assert_eq!(Rounding::unusual(ONE, 0x48).of(70), 64);
        assert_eq!(GRID.of(-40), -64);
    }
}
