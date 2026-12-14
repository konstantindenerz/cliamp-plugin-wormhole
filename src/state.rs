use libm::{floor, sin};

pub const BANDS: usize = 10;

// The tunnel moves in steps of TICK seconds, however often cliamp draws.
pub const TICK: f64 = 0.025;

pub const RINGS: f64 = 10.0;
// A ring shows at the mouth this many ring spacings after it starts.
pub const ENTRY: f64 = 1.5;
pub const SHAPES: usize = RINGS as usize + 2; // rings that keep their band levels
pub const FORMS: f64 = 4.0; // cross-sections: circle, hexagon, square, star
pub const QUIET: f64 = 0.5; // s of silence before the tunnel stops and holds its bend and twist
pub const SPARKS: usize = 18;
pub const WAVES: usize = 4;
pub const GAPS: usize = 8; // kick gaps the tempo is the median of

pub const NEVER: f64 = f64::NEG_INFINITY;

// Kick, snare, hi-hat: a sudden rise over bands from..=to (counted from 0),
// judged against how much they usually rise. gap is the least distance
// between two hits in ticks: at most 240 kicks a minute.
pub struct Onset {
    pub from: usize,
    pub to: usize,
    pub k: f64,
    pub floor: f64,
    pub gap: u32,
    pub mean: f64,
    pub dev: f64,
    pub since: u32,
}

impl Onset {
    fn new(from: usize, to: usize, k: f64, floor: f64, gap: u32) -> Onset {
        Onset {
            from,
            to,
            k,
            floor,
            gap,
            mean: 0.03,
            dev: 0.02,
            since: gap,
        }
    }
}

// A kick's shock wave. strength 0 is a slot not used yet.
#[derive(Clone, Copy)]
pub struct Wave {
    pub at: f64,
    pub strength: f64,
}

#[derive(Clone, Copy)]
pub struct Spark {
    pub angle: f64,
    pub z: f64,
    pub at: f64,
    pub travel: f64,
}

pub struct State {
    pub travel: f64, // laps
    pub speed: f64,  // laps/s
    pub loud: f64,
    pub clock: f64, // playback seconds, frozen while paused
    pub bend_phase: f64,
    pub twist: f64,
    pub playing: bool,
    pub deaf: f64, // s left without hits
    pub has_prev: bool,
    // Tempo: kick gaps and beat period in s (0 = none yet), confidence 0..1.
    pub counted: usize,
    pub last_kick: f64,
    pub beat: f64,
    pub sure: f64,
    pub spiral: f64,
    pub tone: f64,
    pub tone_lo: f64,
    pub tone_hi: f64,
    pub form: f64,
    pub form_shift: f64,
    pub jump: f64,
    pub fast_e: f64,
    pub slow_e: f64,
    pub warp_at: f64,
    pub warp: f64,
    pub star_travel: f64,
    pub heard: f64, // s of music since the last silence
    pub quiet: f64, // s of silence
    pub next_wave: usize,
    pub rock: f64,
    pub rock_to: f64,
    pub rock_side: f64,
    pub struck: u64, // sparks so far, also seeds the next spark's position
    pub born: i64,   // the newest ring that reached the mouth
    pub lo: [f64; BANDS],
    pub hi: [f64; BANDS],
    pub glow: [f64; BANDS], // live band levels
    pub prev: [f64; BANDS],
    pub typical: [f64; 3], // recent hit ratios
    pub gaps: [f64; GAPS],
    pub waves: [Wave; WAVES],
    pub sparks: [Spark; SPARKS],
    pub shapes: [[f64; BANDS]; SHAPES], // the glow each ring had at the mouth
    pub last_bands: [f64; BANDS],       // the bands of the frame before
    pub onsets: [Onset; 3],
}

impl State {
    pub fn new() -> State {
        State {
            travel: 0.0,
            speed: 0.0,
            loud: 0.0,
            clock: 0.0,
            bend_phase: 0.0,
            twist: 0.0,
            playing: false,
            deaf: 0.0,
            has_prev: false,
            counted: 0,
            last_kick: NEVER,
            beat: 0.0,
            sure: 0.0,
            spiral: 0.0,
            tone: 0.0,
            tone_lo: 1.0,
            tone_hi: 0.0,
            form: 0.0,
            form_shift: 0.0,
            jump: 0.0,
            fast_e: 0.0,
            slow_e: 0.0,
            warp_at: NEVER,
            warp: 0.0,
            star_travel: 0.0,
            heard: 0.0,
            quiet: QUIET,
            next_wave: 0,
            rock: 0.0,
            rock_to: 0.0,
            rock_side: 1.0,
            struck: 0,
            born: floor(-ENTRY) as i64,
            lo: [1.0; BANDS], // start wide open
            hi: [0.0; BANDS],
            glow: [0.0; BANDS],
            prev: [0.0; BANDS],
            typical: [0.0; 3],
            gaps: [0.0; GAPS],
            waves: [Wave {
                at: 0.0,
                strength: 0.0,
            }; WAVES],
            sparks: [Spark {
                angle: 0.0,
                z: 0.0,
                at: NEVER,
                travel: 0.0,
            }; SPARKS],
            shapes: [[0.0; BANDS]; SHAPES],
            last_bands: [0.0; BANDS],
            onsets: [
                Onset::new(0, 2, 2.0, 0.05, 10),
                Onset::new(3, 5, 2.0, 0.04, 8),
                Onset::new(6, 9, 1.8, 0.025, 6),
            ],
        }
    }
}

// A fixed pseudo-random value in [0, 1) for item i, a different one per slot.
pub fn hash(i: f64, slot: f64) -> f64 {
    let x = sin(i * 12.9898 + slot * 78.233) * 43758.5453;
    x - floor(x)
}

// Rounds halves away from 0, like the round of the Lua plugin.
pub fn round(x: f64) -> f64 {
    if x < 0.0 {
        -floor(0.5 - x)
    } else {
        floor(x + 0.5)
    }
}
