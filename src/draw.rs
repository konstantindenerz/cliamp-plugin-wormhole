// Drawing: the tunnel as rings and wall lines of Braille dots.
use crate::color::{BEAT, Colors, DIM, HOT, RESET, TEXT};
use crate::state::{BANDS, FORMS, RINGS, SHAPES, State, WAVES, hash};
use libm::{acos, cos, exp, floor, sin};
use std::f64::consts::PI;

pub const MAX_COARSE: usize = 4;

// Tunnel size at depth 1 as a share of the panel.
const MOUTH: f64 = 0.12;
const FAR: f64 = 0.85;
const NEAR: f64 = 0.08;
const INNER: f64 = 1.0 / FAR; // the same span in 1/z
const REACH: f64 = 1.0 / NEAR - INNER;
const SHOWN: f64 = 0.7; // rings fade in until this depth
const BRIGHT: f64 = 0.45; // rings nearer than this are bright
const FLAT: f64 = 0.35; // min height/width
const BEND: f64 = 0.2; // how far the far end bends
// Spectral rings: bulge by up to this share where the band was loud.
const SPECTRAL: f64 = 0.3;
const STAR_DEPTH: f64 = 0.3;

// Hyperspace.
const WARP_SHOWN: f64 = 0.05;
const WARP_WIDEN: f64 = 0.25;
const WARP_SMEAR: f64 = 0.8; // in 1/z
const STARS: usize = 40;
const STAR_TAIL: f64 = 4.0; // in 1/z at full warp

// Bass shock wave; width in 1/z.
const WAVE_TIME: f64 = 0.5;
const WAVE_WIDTH: f64 = 0.7;
const SWELL: f64 = 0.15;
const WAVE_LIT: f64 = 0.4;
const WAVE_HOT: f64 = 0.75;

// Sparks.
const SPARK_LIFE: f64 = 0.25;
const SPARK_TAIL: f64 = 0.15;
const SPARK_RUSH: f64 = 0.6;
const MAX_STREAK: f64 = 512.0; // longest streak in dots
// The most dots of a wall line. The host allows panels of up to 1024x1024
// cells, 4096 dots high, so only a wild projection reaches it.
const MAX_WALL: f64 = 8192.0;
// Panel cells per level of coarseness a panel starts with. A frame that
// takes too long closes the plugin before it can learn to set fewer dots, so
// a huge panel starts coarse.
const CELLS_PER_LEVEL: usize = 60_000;

// The dots of a cell as Braille bits, row by row.
const DOT: [u8; 8] = [1, 8, 2, 16, 4, 32, 64, 128];

const ZERO: [f64; BANDS] = [0.0; BANDS];

// The side of the hexagon and of the square, as an angle.
const SEG: [f64; 2] = [2.0 * PI / 6.0, 2.0 * PI / 4.0];

// max and min the way Lua has them: a NaN in the first place stays, one in
// the second place is passed over.
fn max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

// Lua's %: the result has the sign of m.
fn modulo(a: f64, m: f64) -> f64 {
    a - floor(a / m) * m
}

#[derive(Default)]
pub struct Canvas {
    pub coarse: usize, // draw every dot, or only one in this many
    pub least: usize,  // the coarseness the panel size asks for at least

    // The narrowest point of each cross-section.
    slim: [f64; 4],

    // One entry per character cell: its dots and its tier.
    bits: Vec<u8>,
    tiers: Vec<u8>,

    // Panel size in dots and in cells.
    w: f64,
    h: f64,
    cols: usize,
    rows: usize,

    // The frame that draw works on.
    half_w: f64,
    half_h: f64,
    rx: f64,
    ry: f64,
    bend_x: f64,
    bend_y: f64,
    form_i: f64, // NaN or 4 when the form is off the table, as in Lua
    form_f: f64,
    slimmest: f64, // the smallest radius of the outline, a little under
    travel: f64,
    twist: f64,
    rock: f64,
    spiral: f64,
    warp: f64,
    born: i64,
    glow: [f64; BANDS],
    shapes: [[f64; BANDS]; SHAPES],
    fronts: [f64; WAVES],
    strengths: [f64; WAVES],
    nfronts: usize,
}

impl Canvas {
    pub fn new() -> Canvas {
        Canvas {
            coarse: 1,
            least: 1,
            slim: [
                1.0,
                cos(PI / 6.0),
                cos(PI / 4.0),
                1.0 / (1.0 + 2.0 * STAR_DEPTH),
            ],
            ..Default::default()
        }
    }

    pub fn resize(&mut self, rows: usize, cols: usize) {
        self.rows = rows;
        self.cols = cols;
        self.w = (cols * 2) as f64;
        self.h = (rows * 4) as f64;
        self.bits = vec![0; rows * cols];
        self.tiers = vec![0; rows * cols];
        self.least = (rows * cols).div_ceil(CELLS_PER_LEVEL).clamp(1, MAX_COARSE);
        self.coarse = self.coarse.max(self.least);
    }

    // SLIM[kind] of the Lua plugin: nil for a kind off the table.
    fn slim(&self, kind: f64) -> Option<f64> {
        match kind {
            0.0 => Some(self.slim[0]),
            1.0 => Some(self.slim[1]),
            2.0 => Some(self.slim[2]),
            3.0 => Some(self.slim[3]),
            _ => None,
        }
    }

    // dot sets the dot that holds the point. It rounds down, so a point just off
    // the left or top edge stays off the panel.
    fn dot(&mut self, x: f64, y: f64, tier: u8) {
        if !(x >= 0.0 && x < self.w && y >= 0.0 && y < self.h) {
            return;
        }
        let (xi, yi) = (floor(x) as usize, floor(y) as usize);
        let c = yi / 4 * self.cols + xi / 2;
        self.bits[c] |= DOT[yi % 4 * 2 + xi % 2];
        if tier > self.tiers[c] {
            self.tiers[c] = tier;
        }
    }

    // The radius of one cross-section at wall angle a, at most 1. A polygon has
    // its corners at 1.
    fn radius(&self, kind: f64, a: f64) -> f64 {
        if kind == 1.0 || kind == 2.0 {
            let seg = SEG[kind as usize - 1];
            return self.slim[kind as usize] / cos(a - seg * floor(a / seg) - seg / 2.0);
        } else if kind == 3.0 {
            return 1.0 / (1.0 + STAR_DEPTH * (1.0 - cos(5.0 * a)));
        }
        1.0
    }

    // outline is the radius of the current shape mixed with the next one.
    fn outline(&self, a: f64) -> f64 {
        let cur = self.radius(self.form_i, a);
        if self.form_f == 0.0 {
            return cur;
        }
        cur + (self.radius(modulo(self.form_i + 1.0, FORMS), a) - cur) * self.form_f
    }

    // The band levels that ring took along; the live ones before the mouth, none
    // once it is long gone.
    fn ring_levels(&self, nth: f64) -> &[f64; BANDS] {
        if nth <= (self.born - SHAPES as i64) as f64 {
            return &ZERO;
        } else if nth <= self.born as f64 {
            return &self.shapes[(nth as i64).rem_euclid(SHAPES as i64) as usize];
        }
        &self.glow
    }

    // swell is how much the shock waves widen the tunnel at depth z.
    fn swell(&self, z: f64) -> f64 {
        let mut share = 0.0;
        for i in 0..self.nfronts {
            let off = (1.0 / z - self.fronts[i]) / WAVE_WIDTH;
            share = max(share, self.strengths[i] * exp(-off * off));
        }
        SWELL * share
    }

    // at maps wall angle a and depth z to a screen dot. The spiral turns the wall
    // more the nearer it is. The wall bulges where its ring was loud: bass at the
    // bottom, treble at the top.
    fn at(&self, a: f64, z: f64, scale: f64) -> (f64, f64) {
        let (sine, cosine) = (sin(a + self.spiral / z), cos(a + self.spiral / z));
        let n = (z - 1.0 + self.travel) * RINGS;
        let nth = floor(n);
        let u = acos(sine) / PI * (BANDS - 1) as f64;
        let loud = bulge(
            self.ring_levels(nth),
            self.ring_levels(nth + 1.0),
            n - nth,
            u,
        );
        let grow = scale * self.outline(a) * (1.0 + SPECTRAL * loud) / z;
        let x = self.half_w * (1.0 + self.bend_x * z * z) + self.rx * cosine * grow;
        (
            x,
            self.half_h * (1.0 + self.bend_y * z * z) + self.ry * sine * grow,
        )
    }

    // streak draws a line whose first third is tier head and the rest tier tail.
    // Capped, so a wild projection stays cheap.
    fn streak(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, head: u8, tail: u8) {
        let span = max((x1 - x0).abs(), (y1 - y0).abs());
        // span is never below 0, so this is the "not (span < huge)" of Lua.
        if !span.is_finite() {
            return;
        }
        let steps = min(MAX_STREAK, floor(span) + 1.0);
        for i in 0..=steps as usize {
            let t = i as f64 / steps;
            let tier = if 3.0 * (i as f64) < steps { head } else { tail };
            self.dot(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, tier);
        }
    }

    // ring draws the fraction shown of the ring at depth z. In hyperspace every
    // few dots smear back towards the mouth.
    fn ring(&mut self, z: f64, shown: f64, tier: u8) {
        let scale = 1.0 + self.swell(z);
        let points = floor(2.0 * PI * max(self.rx, self.ry) * scale * (1.0 + SPECTRAL) / z) + 8.0;
        let points = max(8.0, floor(points / self.coarse as f64));
        let smears = self.warp > WARP_SHOWN;
        let smear = 1.0 / max(INNER, 1.0 / z - WARP_SMEAR * self.warp);
        let every = max(1.0, floor(points / 16.0)) as usize;

        // What the dots of a ring share.
        let cx = self.half_w * (1.0 + self.bend_x * z * z);
        let cy = self.half_h * (1.0 + self.bend_y * z * z);
        let n = (z - 1.0 + self.travel) * RINGS;
        let nth = floor(n);
        let (here, beyond, mix) = (
            *self.ring_levels(nth),
            *self.ring_levels(nth + 1.0),
            n - nth,
        );
        let turn = self.spiral / z;

        // Most of a near ring is off the panel: a dot cannot show where even the
        // smallest radius it may have is outside. A running rotation finds those
        // dots without a sine for each.
        let least = scale * self.slimmest / z;
        let (left, right) = (-cx / (self.rx * least), (self.w - cx) / (self.rx * least));
        let (top, bottom) = (-cy / (self.ry * least), (self.h - cy) / (self.ry * least));
        let step = 2.0 * PI / points;
        let (cstep, sstep) = (cos(step), sin(step));
        let base = self.twist + self.rock + turn;
        let (mut c, mut sn) = (cos(base), sin(base));
        // The 7 spreads the dots that show around the ring: dot i shows when
        // i * 7 % points is below the quota.
        let (mut spread, quota) = (0.0, shown * points);
        for i in 0..points as usize {
            if spread < quota {
                let smeared = smears && i % every == 0;
                if smeared || (c > left && c < right && sn > top && sn < bottom) {
                    let a = 2.0 * PI * i as f64 / points + self.twist + self.rock;
                    let (sine, cosine) = (sin(a + turn), cos(a + turn));
                    let loud = bulge(&here, &beyond, mix, acos(sine) / PI * (BANDS - 1) as f64);
                    let grow = scale * self.outline(a) * (1.0 + SPECTRAL * loud) / z;
                    let (x, y) = (cx + self.rx * cosine * grow, cy + self.ry * sine * grow);
                    if smeared {
                        let (x1, y1) = self.at(a, smear, scale);
                        self.streak(x, y, x1, y1, tier, tier);
                    } else {
                        self.dot(x, y, tier);
                    }
                }
            }
            spread += 7.0;
            if spread >= points {
                spread -= points;
            }
            (c, sn) = (c * cstep - sn * sstep, sn * cstep + c * sstep);
        }
    }

    // aim sets up the projection of the frame.
    fn aim(&mut self, s: &State) {
        (self.travel, self.twist, self.rock, self.spiral) = (s.travel, s.twist, s.rock, s.spiral);
        (self.warp, self.born, self.glow, self.shapes) = (s.warp, s.born, s.glow, s.shapes);
        (self.half_w, self.half_h) = (self.w / 2.0, self.h / 2.0);
        let tunnel_h = max(self.half_h, FLAT * self.half_w);
        // At least 5 dots, or the far rings merge in short panels.
        let mouth = max(MOUTH, 5.0 / tunnel_h) * (1.0 + WARP_WIDEN * self.warp);
        (self.rx, self.ry) = (mouth * self.half_w, mouth * tunnel_h);
        let reach = BEND * (1.0 + 0.5 * s.loud);
        self.bend_x = reach * sin(s.bend_phase);
        self.bend_y = 0.6 * reach * sin(0.7 * s.bend_phase);
        let form = modulo(s.form + s.form_shift, FORMS);
        (self.form_i, self.form_f) = (floor(form), form - floor(form));
        let mut slimmest = self.slim(self.form_i).unwrap_or(1.0);
        if self.form_f > 0.0 {
            // formF > 0 leaves formI in 0..=3, so the next form is in the table.
            let next = self.slim(modulo(self.form_i + 1.0, FORMS)).unwrap_or(1.0);
            slimmest = min(slimmest, next);
        }
        self.slimmest = slimmest * (1.0 - 1e-6);

        self.nfronts = 0;
        for wave in &s.waves {
            let age = s.clock - wave.at;
            if wave.strength != 0.0 && (0.0..=WAVE_TIME).contains(&age) {
                self.fronts[self.nfronts] = INNER + REACH * age / WAVE_TIME;
                self.strengths[self.nfronts] = wave.strength;
                self.nfronts += 1;
            }
        }
    }

    // One wall line per 4 dot rows. Step evenly in 1/z so the dots are evenly
    // spaced.
    fn walls(&mut self) {
        let lines = 8.max(16.min(self.rows));
        for line in 0..lines {
            let a = 2.0 * PI * line as f64 / lines as f64 + self.twist + self.rock;
            let (x0, y0) = self.at(a, FAR, 1.0);
            let (x1, y1) = self.at(a, NEAR, 1.0);
            let span = floor(max((x1 - x0).abs(), (y1 - y0).abs()));
            let steps = min(MAX_WALL, max(1.0, floor((span + 1.0) / self.coarse as f64)));
            let wide = self.outline(a);
            // Without a spiral the line is straight.
            let (mut sine, mut cosine) = (sin(a), cos(a));
            let mut u = acos(sine) / PI * (BANDS - 1) as f64;
            for i in 0..=steps as usize {
                let z = 1.0 / (INNER + REACH * (i as f64 / steps));
                if self.spiral != 0.0 {
                    (sine, cosine) = (sin(a + self.spiral / z), cos(a + self.spiral / z));
                    u = acos(sine) / PI * (BANDS - 1) as f64;
                }
                let cx = self.half_w * (1.0 + self.bend_x * z * z);
                let cy = self.half_h * (1.0 + self.bend_y * z * z);
                // The nearest the dot can be to the center. Past the edge there,
                // it is off the panel for sure.
                let least = wide * (1.0 - 1e-6) / z;
                let (x, y) = (cx + self.rx * cosine * least, cy + self.ry * sine * least);
                if x >= 0.0 && x < self.w && y >= 0.0 && y < self.h {
                    let n = (z - 1.0 + self.travel) * RINGS;
                    let nth = floor(n);
                    let loud = bulge(
                        self.ring_levels(nth),
                        self.ring_levels(nth + 1.0),
                        n - nth,
                        u,
                    );
                    let grow = (1.0 + self.swell(z)) * wide * (1.0 + SPECTRAL * loud) / z;
                    self.dot(
                        cx + self.rx * cosine * grow,
                        cy + self.ry * sine * grow,
                        DIM,
                    );
                }
            }
        }
    }

    // Ring n enters at the mouth when travel reaches n/RINGS. A wave front is a
    // ring of its own.
    fn rings(&mut self) {
        let newest = floor(self.travel * RINGS);
        // A float loop like Lua's: a NaN travel draws no rings.
        let mut nth = newest - RINGS + 1.0;
        while nth <= newest {
            let z = 1.0 - self.travel + nth / RINGS;
            if (NEAR..=FAR).contains(&z) {
                let lift = self.swell(z);
                let mut tier = DIM;
                if lift > WAVE_HOT * SWELL {
                    tier = HOT;
                } else if lift > WAVE_LIT * SWELL || self.warp > 0.5 {
                    tier = BEAT;
                } else if z < BRIGHT {
                    tier = TEXT;
                }
                // Fade in at the mouth.
                self.ring(z, max(0.0, min(1.0, (FAR - z) / (FAR - SHOWN))), tier);
            }
            nth += 1.0;
        }
        for i in 0..self.nfronts {
            let tier = if self.strengths[i] >= WAVE_HOT {
                HOT
            } else {
                BEAT
            };
            self.ring(1.0 / self.fronts[i], 1.0, tier);
        }
    }

    fn sparks(&mut self, s: &State) {
        for spark in &s.sparks {
            let age = s.clock - spark.at;
            let head = spark.z - (self.travel - spark.travel) - SPARK_RUSH * age;
            if age <= SPARK_LIFE && head >= NEAR {
                let a = spark.angle + self.twist + self.rock;
                let tail = head + SPARK_TAIL;
                let (x0, y0) = self.at(a, head, 1.0 + self.swell(head));
                let (x1, y1) = self.at(a, tail, 1.0 + self.swell(tail));
                self.streak(x0, y0, x1, y1, TEXT, BEAT);
            }
        }
    }

    // Star streaks in hyperspace.
    fn stars(&mut self, s: &State) {
        for i in 0..STARS {
            let i = i as f64;
            let head = INNER + REACH * modulo(hash(i, 2.0) + s.star_travel, 1.0);
            let tail = max(INNER, head - STAR_TAIL * self.warp);
            let a = 2.0 * PI * hash(i, 3.0) + self.twist;
            let scale = 0.4 + 0.5 * hash(i, 4.0);
            let (x0, y0) = self.at(a, 1.0 / head, scale);
            let (x1, y1) = self.at(a, 1.0 / tail, scale);
            self.streak(x0, y0, x1, y1, HOT, BEAT);
        }
    }

    // text packs the cells into lines of colored Braille. A blank cell joins the
    // color that runs: it paints nothing.
    fn text(&self, colors: &Colors) -> String {
        // 3 bytes a glyph, the rest for the colors.
        let mut out = String::with_capacity(self.rows * (self.cols * 3 + 32));
        let mut c = 0;
        for row in 0..self.rows {
            let mut tier = 0;
            for _ in 0..self.cols {
                let t = self.tiers[c];
                if t != 0 && t != tier {
                    if tier != 0 {
                        out.push_str(RESET);
                    }
                    out.push_str(colors.tier(t));
                    tier = t;
                }
                out.push(char::from_u32(0x2800 + self.bits[c] as u32).unwrap());
                c += 1;
            }
            if tier != 0 {
                out.push_str(RESET);
            }
            if row + 1 < self.rows {
                out.push('\n');
            }
        }
        out
    }

    pub fn draw(&mut self, s: &State, colors: &Colors) -> String {
        self.bits.fill(0);
        self.tiers.fill(0);
        self.aim(s);
        self.walls();
        self.rings();
        self.sparks(s);
        if self.warp > WARP_SHOWN {
            self.stars(s);
        }
        self.text(colors)
    }
}

// bulge is how loud the wall was at band position u, 0 for the lowest band
// to BANDS-1 for the highest, between the levels of two rings.
fn bulge(here: &[f64; BANDS], beyond: &[f64; BANDS], mix: f64, u: f64) -> f64 {
    let band = min(floor(u), (BANDS - 2) as f64);
    let up = u - band;
    // A NaN u, which Lua fails on, reads band 0; its NaN up spoils the result.
    let b = band as usize;
    let level = here[b] * (1.0 - up) + here[b + 1] * up;
    level + (beyond[b] * (1.0 - up) + beyond[b + 1] * up - level) * mix
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Config;
    use crate::state::{Spark, Wave};
    use cliamp_plugin::json;

    fn colors() -> Colors {
        Colors::new(&Config::from(json!({})))
    }

    // The frame without its color codes.
    fn plain(frame: &str) -> String {
        let mut out = String::new();
        let mut chars = frame.chars();
        while let Some(ch) = chars.next() {
            if ch == '\x1b' {
                for ch in chars.by_ref() {
                    if ch == 'm' {
                        break;
                    }
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    fn render(s: &State, cols: usize, rows: usize) -> String {
        let mut canvas = Canvas::new();
        canvas.resize(rows, cols);
        canvas.draw(s, &colors())
    }

    fn assert_shape(frame: &str, cols: usize, rows: usize) {
        let plain = plain(frame);
        let lines: Vec<&str> = plain.split('\n').collect();
        assert_eq!(lines.len(), rows, "{cols}x{rows}");
        for line in lines {
            assert_eq!(line.chars().count(), cols, "{cols}x{rows}");
            assert!(
                line.chars()
                    .all(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch))
            );
        }
    }

    #[test]
    fn draw_sizes() {
        let s = State::new();
        for (cols, rows) in [(13, 3), (40, 1), (76, 7), (140, 40), (1, 1), (2, 1)] {
            assert_shape(&render(&s, cols, rows), cols, rows);
        }
    }

    #[test]
    fn draw_shows_the_tunnel() {
        let mut s = State::new();
        s.travel = 0.37;
        let frame = plain(&render(&s, 76, 20));
        assert!(frame.chars().any(|ch| ch != '\u{2800}' && ch != '\n'));
    }

    #[test]
    fn draw_nan() {
        // An infinite glow is left out: walls then loops forever, as in Lua.
        for which in 0..3 {
            let mut s = State::new();
            match which {
                0 => s.glow[3] = f64::NAN,
                1 => s.travel = f64::NAN,
                _ => s.form = f64::NAN,
            }
            assert_shape(&render(&s, 40, 12), 40, 12);
        }
    }

    #[test]
    fn draw_warp_waves_and_sparks() {
        let mut s = State::new();
        s.clock = 10.0;
        s.travel = 1.234;
        s.born = 10;
        s.warp = 1.0;
        s.star_travel = 0.6;
        s.spiral = 0.04;
        s.form = 2.5;
        s.glow = [0.5; BANDS];
        s.waves[0] = Wave {
            at: s.clock,
            strength: 1.0,
        };
        for (i, spark) in s.sparks.iter_mut().enumerate() {
            *spark = Spark {
                angle: i as f64,
                z: 0.3,
                at: s.clock - 0.01 * i as f64,
                travel: s.travel,
            };
        }
        let frame = render(&s, 76, 20);
        assert!(frame.contains(colors().tier(HOT)));
        assert_shape(&frame, 76, 20);
        // Fewer dots still give the full panel.
        let mut canvas = Canvas::new();
        canvas.coarse = MAX_COARSE;
        canvas.resize(20, 76);
        assert_shape(&canvas.draw(&s, &colors()), 76, 20);
    }

    #[test]
    fn draw_text_colors() {
        let mut canvas = Canvas::new();
        canvas.resize(2, 3);
        canvas.bits.copy_from_slice(&[1, 0, 2, 0, 0, 255]);
        canvas.tiers.copy_from_slice(&[DIM, 0, HOT, 0, 0, HOT]);
        let colors = colors();
        let want = format!(
            "{}\u{2801}\u{2800}{}{}\u{2802}{}\n\u{2800}\u{2800}{}\u{28ff}{}",
            colors.tier(DIM),
            RESET,
            colors.tier(HOT),
            RESET,
            colors.tier(HOT),
            RESET,
        );
        assert_eq!(canvas.text(&colors), want);
    }

    #[test]
    fn draw_lua_modulo() {
        assert_eq!(modulo(-0.5, 4.0), 3.5);
        assert_eq!(modulo(5.0, 4.0), 1.0);
        assert!(modulo(f64::NAN, 4.0).is_nan());
        assert!(max(f64::NAN, 1.0).is_nan());
        assert_eq!(max(1.0, f64::NAN), 1.0);
    }
}
