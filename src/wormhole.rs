use crate::color::{Colors, Config};
use crate::draw::{Canvas, MAX_COARSE};
use crate::state::{BANDS, State, TICK};
use libm::floor;

pub const FRAME: f64 = 0.05; // what a draw is worth when the clock is no help
const MAX_GAP: f64 = 0.25; // a longer wait between draws is a break, not a slow frame
const MAX_STEPS: usize = 4;
const DRAW_GAP: f64 = 0.04; // s between two draws while the music plays

// cliamp gives a frame 50 ms and closes the plugin if it takes longer. Two
// draws in a row slower than SLOW set fewer dots from then on, a draw faster
// than SWIFT more again.
const SLOW: f64 = 0.03;
const SWIFT: f64 = 0.012;

// What the plugin asks of cliamp. The tests bring their own.
pub trait Host {
    fn now(&mut self) -> f64; // s
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

pub struct Wormhole {
    pub status: Status,
    pub s: State,
    pub canvas: Canvas,
    colors: Colors,

    last_at: Option<f64>,
    last_frame: Option<u64>,
    owed: f64,             // s of playback not yet run as ticks
    shown: Option<String>, // the last frame drawn
    shown_rows: usize,
    shown_cols: usize,
    dirty: bool,
    drawn_at: f64,
    slow: u32,
}

impl Wormhole {
    pub fn new(config: &Config) -> Wormhole {
        Wormhole {
            status: Status::Playing,
            s: State::new(),
            canvas: Canvas::new(),
            colors: Colors::new(config),
            last_at: None,
            last_frame: None,
            owed: 0.0,
            shown: None,
            shown_rows: 0,
            shown_cols: 0,
            dirty: true,
            drawn_at: 0.0,
            slow: 0,
        }
    }

    pub fn init(&mut self) {
        self.s = State::new();
        self.last_at = None;
        self.last_frame = None;
        self.owed = 0.0;
        self.dirty = true;
    }

    pub fn render(
        &mut self,
        host: &mut impl Host,
        bands: &[f64; BANDS],
        frame: u64,
        rows: usize,
        cols: usize,
    ) -> &str {
        if rows == 0 || cols == 0 {
            return "";
        }

        let now = host.now();
        let flying = self.s.speed != 0.0;
        if self.status == Status::Stopped {
            self.dirty |= flying;
            self.s.speed = 0.0;
            self.s.playing = false;
            self.last_at = None;
        } else if self.status == Status::Paused || self.last_frame != Some(frame) {
            // cliamp also draws between its ticks, on a key press for one. The
            // bands are new only when the frame is; a pause holds the frame.
            // The clock of cliamp counts whole milliseconds, so two draws can
            // share one. That is no time, not a break.
            let mut dt = self.last_at.map_or(FRAME, |at| now - at);
            if dt < 0.0 || dt > MAX_GAP {
                dt = FRAME;
                if self.status == Status::Paused {
                    // The ticks of a pause thin out before the tunnel is at rest.
                    self.s.speed = 0.0;
                }
                self.s.playing = false;
            }
            self.last_at = Some(now);
            self.last_frame = Some(frame);
            self.owed += dt;
            let steps = usize::min(MAX_STEPS, floor((self.owed + 1e-6) / TICK) as usize);
            self.owed -= steps as f64 * TICK;
            if self.owed > TICK {
                self.owed = 0.0;
            }
            if self.status == Status::Paused {
                for _ in 0..steps {
                    self.s.rest();
                }
            } else if steps > 0 {
                self.s.play(bands, steps);
            }
            self.dirty |= steps > 0 && (flying || self.status != Status::Paused);
        }

        if rows != self.shown_rows || cols != self.shown_cols {
            self.canvas.resize(rows, cols);
            self.shown = None;
            self.shown_rows = rows;
            self.shown_cols = cols;
        }
        // cliamp shows 20 frames a second, so a frame drawn sooner is wasted.
        if self.shown.is_none()
            || self.dirty && (now - self.drawn_at > DRAW_GAP || self.status != Status::Playing)
        {
            self.shown = Some(self.canvas.draw(&self.s, &self.colors));
            let took = host.now() - now;
            self.slow = if took > SLOW { self.slow + 1 } else { 0 };
            if self.slow > 1 && self.canvas.coarse < MAX_COARSE {
                self.canvas.coarse += 1;
                self.slow = 0;
            } else if took < SWIFT && self.canvas.coarse > self.canvas.least {
                self.canvas.coarse -= 1;
            }
            self.dirty = false;
            self.drawn_at = now;
        }
        self.shown.as_deref().expect("drawn above")
    }
}
