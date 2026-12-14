use crate::state::{
    BANDS, ENTRY, FORMS, GAPS, QUIET, RINGS, SHAPES, SPARKS, State, TICK, WAVES, hash, round,
};
use core::f64::consts::PI;
use libm::{exp, floor};

// Speed in laps/s (one lap = tunnel depth). Top speed keeps a frame under
// 1/4 ring spacing, or the rings seem to run backwards.
const CRUISE: f64 = 0.15;
const LOUD_GAIN: f64 = 0.1;
const TOP_SPEED: f64 = 0.45;

// Tempo: median of the last kick gaps, folded into 60..180 BPM.
const FOLD_SLACK: f64 = TICK; // a kick lands a tick early or late
const SURE_STEP: f64 = 0.25;
const SURE_WAIT: f64 = 2.0; // s without a kick before the confidence fades
const LOCK: f64 = 0.3; // speed change per ring of phase error
const LOCK_MAX: f64 = 0.15;
const TWIST_BEAT: f64 = 0.06; // rad/s of wall rotation per beat/s
const SPIRAL: f64 = 0.04; // rad per unit of 1/z, per beat/s

// How fast the far end bends and the wall turns.
const BEND_RATE: f64 = 0.08;
const BEND_LOUD: f64 = 0.25;
const TWIST: f64 = 0.05;
const TWIST_LOUD: f64 = 0.15;

// The cross-section follows the tone against its recent range.
const TONE_RELAX: f64 = 0.01;
const TONE_SPAN: f64 = 0.05;

// Hyperspace: the short energy average jumps above the long one.
const DROP_RATIO: f64 = 1.5;
const DROP_FLOOR: f64 = 0.12;
const DROP_GAP: f64 = 8.0; // s between drops
const DROP_WARM: f64 = 4.0; // s of music before a drop counts
const SILENCE: f64 = 0.02;
const DEAF: f64 = 0.3; // s without hits while the bands rise again after a break
const WARP_RISE: f64 = 0.15;
const WARP_FADE: f64 = 0.6;
const WARP_LIFE: f64 = 2.5;
const STAR_RATE: f64 = 3.0; // laps/s of the star field at full warp

// A hit as strong as the recent ones gets this strength.
const HIT_TYPICAL: f64 = 0.6;
// Snare: rock the wall, alternating sides.
const ROCK: f64 = 0.1;
// Hi-hat: sparks in the top third of the wall, where the rings show the
// treble.
const SPARK_HIT: f64 = 6.0;
const SPARK_NEAR: f64 = 0.2;
const SPARK_FAR: f64 = 0.5;
const SPARK_ARC: f64 = 2.0 * PI / 3.0;

// Per-band min/max tracking.
const BAND_RELAX: f64 = 0.08;
const BAND_SPAN: f64 = 0.12;

// The drums, in the order of the onsets.
const KICK: usize = 0;
const SNARE: usize = 1;

// Share of the way to the target that one tick covers at rate r per second.
fn per_tick(r: f64) -> f64 {
    1.0 - exp(-r * TICK)
}

// The rates per second. They go through per_tick where they are used.
const K_SPEED: f64 = 2.0;
const K_FALL: f64 = 2.5;
const K_LOUD: f64 = 1.5;
const K_GLOW_UP: f64 = 12.0;
const K_GLOW_DOWN: f64 = 6.0;
const K_ROCK: f64 = 14.0;
const K_SPIRAL: f64 = 0.5;
const K_TONE: f64 = 1.0;
const K_FORM: f64 = 0.4;
const K_SHIFT: f64 = 3.0;
const K_FAST: f64 = 4.0;
const K_SLOW: f64 = 0.15;

// cliamp eases the bands and hands over where they are at the end of a
// frame, faster up than down. These are its two rates.
const EASE_UP: f64 = 34.0;
const EASE_DOWN: f64 = 10.0;

impl State {
    // levels tracks each band against its own recent range and returns the
    // overall loudness, 0..1.
    fn levels(&mut self, bands: &[f64; BANDS]) -> f64 {
        let (lo, hi, glow) = (&mut self.lo, &mut self.hi, &mut self.glow);
        let mut loud = 0.0;
        for i in 0..BANDS {
            let b = bands[i];
            hi[i] = f64::max(b, hi[i] - BAND_RELAX * TICK);
            lo[i] = f64::min(b, lo[i] + BAND_RELAX * TICK);
            let level = (b - lo[i]) / f64::max(hi[i] - lo[i], BAND_SPAN);
            let g = glow[i];
            let k = per_tick(if level > g { K_GLOW_UP } else { K_GLOW_DOWN });
            glow[i] = g + (level - g) * k;
            loud += level / BANDS as f64;
        }
        loud
    }

    fn kick(&mut self, strength: f64) {
        let wave = &mut self.waves[self.next_wave];
        wave.at = self.clock;
        wave.strength = strength;
        self.next_wave = (self.next_wave + 1) % WAVES;

        let mut gap = self.clock - self.last_kick;
        self.last_kick = self.clock;
        if gap < 0.25 || gap > 2.0 {
            return; // no beat
        }
        // Fold into 60..180 BPM.
        while gap < 60.0 / 180.0 - FOLD_SLACK {
            gap *= 2.0;
        }
        while gap > 1.0 {
            gap /= 2.0;
        }
        // Confidence grows only while the kicks agree with the tempo.
        if self.beat == 0.0 || f64::abs(gap - self.beat) < 0.1 * self.beat {
            self.sure = f64::min(1.0, self.sure + SURE_STEP);
        } else {
            self.sure = f64::max(0.0, self.sure - SURE_STEP / 2.0);
        }
        self.gaps[self.counted % GAPS] = gap;
        self.counted += 1;
        let mut sorted = [0.0; GAPS];
        let n = usize::min(self.counted, GAPS);
        sorted[..n].copy_from_slice(&self.gaps[..n]);
        let sorted = &mut sorted[..n];
        sorted.sort_by(f64::total_cmp);
        self.beat = sorted[n / 2];
    }

    // strike throws sparks at the top of the wall, where the rings show the
    // treble. From there they turn with the wall.
    fn strike(&mut self, strength: f64) {
        let count = f64::max(1.0, round(strength * SPARK_HIT)) as usize;
        for _ in 0..count {
            let n = self.struck as f64;
            let z = SPARK_NEAR + (SPARK_FAR - SPARK_NEAR) * hash(n, 1.0);
            let top = -PI / 2.0 + (hash(n, 0.0) - 0.5) * SPARK_ARC;
            let angle = top - self.twist - self.rock - self.spiral / z;
            let spark = &mut self.sparks[(self.struck % SPARKS as u64) as usize];
            spark.angle = angle;
            spark.z = z;
            spark.at = self.clock;
            spark.travel = self.travel;
            self.struck += 1;
        }
    }

    // hits finds kick, snare and hi-hat as rises, not levels: a louder bass
    // floor must not hide the kicks.
    fn hits(&mut self, bands: &[f64; BANDS]) {
        if self.has_prev {
            for part in 0..self.onsets.len() {
                let o = &mut self.onsets[part];
                let mut rise = 0.0;
                for i in o.from..=o.to {
                    rise += f64::max(0.0, bands[i] - self.prev[i]);
                }
                let threshold = f64::max(o.mean + o.k * o.dev, o.floor);
                let hit = rise > threshold && o.since + 1 >= o.gap;
                o.mean = o.mean * 0.92 + rise * 0.08;
                o.dev = o.dev * 0.92 + f64::abs(rise - o.mean) * 0.08;
                o.since = if hit { 0 } else { o.since.saturating_add(1) };
                if hit && self.deaf <= 0.0 {
                    // Judge the hit against the recent ones, or every kick looks hard.
                    let (ratio, usual) = (rise / threshold, self.typical[part]);
                    let mut strength = HIT_TYPICAL;
                    if usual > 0.0 {
                        strength = f64::min(1.0, HIT_TYPICAL * ratio / usual);
                        self.typical[part] = usual + (ratio - usual) * 0.2;
                    } else {
                        self.typical[part] = ratio;
                    }
                    if part == KICK {
                        self.kick(strength);
                    } else if part == SNARE {
                        self.rock_to = self.rock_side * ROCK;
                        self.rock_side = -self.rock_side;
                    } else {
                        self.strike(strength);
                    }
                }
            }
        }
        self.has_prev = true;
        self.prev = *bands;
    }

    // morph picks the cross-section from the tone, 0 for all bass to 1 for
    // all treble, against its recent range. Near silence has no tone.
    fn morph(&mut self, bands: &[f64; BANDS], sum: f64) {
        if sum > 1e-3 {
            let mut moment = 0.0;
            for (i, b) in bands.iter().enumerate() {
                moment += i as f64 * b;
            }
            let tone = moment / sum / (BANDS - 1) as f64;
            if self.tone_hi < self.tone_lo {
                // The first sound sets the range.
                self.tone = tone;
                self.tone_lo = tone;
                self.tone_hi = tone;
            }
            self.tone += (tone - self.tone) * per_tick(K_TONE);
            self.tone_hi = f64::max(self.tone, self.tone_hi - TONE_RELAX * TICK);
            self.tone_lo = f64::min(self.tone, self.tone_lo + TONE_RELAX * TICK);
            let target = (self.tone - self.tone_lo)
                / f64::max(self.tone_hi - self.tone_lo, TONE_SPAN)
                * (FORMS - 1.0);
            self.form += (target - self.form) * per_tick(K_FORM);
        }
        self.form_shift += (self.jump - self.form_shift) * per_tick(K_SHIFT);
    }

    // dive finds drops in the raw energy and runs the hyperspace envelope.
    fn dive(&mut self, energy: f64) {
        if energy < SILENCE {
            self.heard = 0.0;
            self.quiet += TICK;
        } else {
            self.quiet = 0.0;
            if self.heard == 0.0 {
                // A track rising out of silence is no drop.
                self.fast_e = energy;
                self.slow_e = energy;
            }
            self.heard += TICK;
        }
        self.fast_e += (energy - self.fast_e) * per_tick(K_FAST);
        // While warming up the long average learns the level as fast as the
        // short one.
        let k = per_tick(if self.heard < DROP_WARM {
            K_FAST
        } else {
            K_SLOW
        });
        self.slow_e += (energy - self.slow_e) * k;
        let drop = self.fast_e > DROP_RATIO * self.slow_e && self.fast_e > DROP_FLOOR;
        if drop && self.heard >= DROP_WARM && self.clock - self.warp_at > DROP_GAP {
            self.warp_at = self.clock;
            self.jump += 1.0;
        }
        let age = self.clock - self.warp_at;
        if age < 0.0 || age > WARP_LIFE {
            self.warp = 0.0;
        } else if age < WARP_RISE {
            self.warp = age / WARP_RISE;
        } else {
            self.warp = exp(-(age - WARP_RISE) / WARP_FADE);
        }
    }

    // target_speed is one ring per beat when the tempo is sure, else the
    // cruise. The tunnel stops when there is nothing to hear.
    fn target_speed(&self) -> f64 {
        if self.quiet >= QUIET {
            return 0.0;
        }
        let mut target = CRUISE + LOUD_GAIN * self.loud;
        if self.beat > 0.0 {
            // Phase error in rings: 0 when a ring reaches the mouth on the kick.
            let mut err = self.travel * RINGS - ENTRY - (self.clock - self.last_kick) / self.beat;
            err = err - round(err);
            // Not clamp: max and min keep the bounds the way Lua does.
            #[allow(clippy::manual_clamp)]
            let lock = f64::max(-LOCK_MAX, f64::min(LOCK_MAX, -LOCK * err)) * (1.0 - self.warp);
            target += ((1.0 + lock) / (self.beat * RINGS) - target) * self.sure;
        }
        target + (TOP_SPEED - target) * self.warp
    }

    // fly moves the tunnel on by a tick and keeps the glow of each ring that
    // reached the mouth.
    fn fly(&mut self) {
        self.travel += self.speed * TICK;
        let newest = floor(self.travel * RINGS - ENTRY) as i64;
        while self.born < newest {
            self.born += 1;
            self.shapes[self.born.rem_euclid(SHAPES as i64) as usize] = self.glow;
        }
    }

    // between gives the bands part of the way through a frame: cliamp hands
    // over where they are at its end. after is the share of the frame gone
    // by, span its length in s.
    fn between(&self, bands: &[f64; BANDS], after: f64, span: f64) -> [f64; BANDS] {
        let up = (1.0 - exp(-EASE_UP * after * span)) / (1.0 - exp(-EASE_UP * span));
        let down = (1.0 - exp(-EASE_DOWN * after * span)) / (1.0 - exp(-EASE_DOWN * span));
        let from = &self.last_bands;
        let mut mid = [0.0; BANDS];
        for i in 0..BANDS {
            let change = bands[i] - from[i];
            mid[i] = from[i] + change * if change > 0.0 { up } else { down };
        }
        mid
    }

    // step is one tick of playback.
    fn step(&mut self, bands: &[f64; BANDS]) {
        self.loud += (self.levels(bands) - self.loud) * per_tick(K_LOUD);
        self.clock += TICK;
        if !self.playing {
            // The bands rise out of the break. That is no drum.
            self.has_prev = false;
            self.deaf = DEAF;
            self.playing = true;
        }
        self.deaf = f64::max(0.0, self.deaf - TICK);
        self.hits(bands);
        self.rock += (self.rock_to - self.rock) * per_tick(K_ROCK);
        if self.clock - self.last_kick > SURE_WAIT {
            self.sure = f64::max(0.0, self.sure - 0.5 * TICK);
        }
        let mut sum = 0.0;
        for b in bands {
            sum += b;
        }
        self.morph(bands, sum);
        self.dive(sum / BANDS as f64);

        self.speed += (self.target_speed() - self.speed) * per_tick(K_SPEED);
        let beats = if self.beat > 0.0 {
            self.sure / self.beat
        } else {
            0.0
        };
        self.spiral += (SPIRAL * beats - self.spiral) * per_tick(K_SPIRAL);
        if self.quiet < QUIET {
            self.bend_phase += (BEND_RATE + BEND_LOUD * self.loud) * TICK;
            self.twist += (TWIST + TWIST_LOUD * self.loud + TWIST_BEAT * beats) * TICK;
        }
        self.star_travel += STAR_RATE * self.warp * TICK;
        self.fly();
    }

    // play runs the ticks of a frame of playback: the last tick gets these
    // bands, the ticks before it the bands on the way there.
    pub fn play(&mut self, bands: &[f64; BANDS], steps: usize) {
        if !self.playing {
            // Nothing to ease from after a break.
            self.last_bands = *bands;
        }
        for i in 1..steps {
            let mid = self.between(bands, i as f64 / steps as f64, steps as f64 * TICK);
            self.step(&mid);
        }
        self.step(bands);
        self.last_bands = *bands;
    }

    // rest is one tick of a pause: the tunnel eases to a stop.
    pub fn rest(&mut self) {
        self.playing = false;
        self.speed = self.speed - self.speed * per_tick(K_FALL);
        if self.speed < 0.01 {
            self.speed = 0.0;
        }
        self.fly();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Plays secs of music with a kick every period s in frames of steps
    // ticks: the low bands jump on the kick and fall back over a few frames.
    fn kicks(s: &mut State, bpm: f64, secs: f64, steps: usize) {
        let period = 60.0 / bpm;
        let frame = steps as f64 * TICK;
        let frames = (secs / frame) as usize;
        let mut next = 0.0;
        let mut since = f64::INFINITY;
        for f in 0..frames {
            let t = f as f64 * frame;
            if t >= next {
                since = 0.0;
                next += period;
            }
            let mut bands = [0.2; BANDS];
            let pulse = exp(-since / 0.08);
            for b in bands.iter_mut().take(3) {
                *b = 0.2 + 0.7 * pulse;
            }
            s.play(&bands, steps);
            since += frame;
        }
    }

    #[test]
    fn steady_kicks_lock_the_beat() {
        let mut s = State::new();
        kicks(&mut s, 128.0, 10.0, 2);
        assert!(
            f64::abs(s.beat - 60.0 / 128.0) < 0.03,
            "beat {} not near {}",
            s.beat,
            60.0 / 128.0
        );
        assert_eq!(s.sure, 1.0);
        assert!(s.speed > 0.0);
        assert!(s.counted > 15);
    }

    #[test]
    fn pause_stops_the_tunnel() {
        let mut s = State::new();
        kicks(&mut s, 128.0, 3.0, 2);
        assert!(s.speed > 0.0);
        let travel = s.travel;
        for _ in 0..200 {
            s.rest();
        }
        assert!(!s.playing);
        assert_eq!(s.speed, 0.0);
        assert!(s.travel > travel);
    }

    #[test]
    fn silence_holds_still() {
        let mut s = State::new();
        for _ in 0..100 {
            s.play(&[0.0; BANDS], 2);
        }
        assert_eq!(s.speed, 0.0);
        assert_eq!(s.travel, 0.0);
        assert!(s.quiet >= QUIET);
        assert_eq!(s.counted, 0);
        assert_eq!(s.born, floor(-ENTRY) as i64);
    }

    #[test]
    fn eased_ticks_end_at_the_bands() {
        let mut s = State::new();
        s.last_bands = [0.0; BANDS];
        let bands = [1.0; BANDS];
        let mid = s.between(&bands, 0.5, 2.0 * TICK);
        assert!(mid[0] > 0.5 && mid[0] < 1.0, "fast rise: {}", mid[0]);
        assert_eq!(s.between(&bands, 1.0, 2.0 * TICK), bands);
    }
}
