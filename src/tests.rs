// The tests run the plugin against a fake cliamp.
use crate::color::Config;
use crate::draw::MAX_COARSE;
use crate::state::BANDS;
use crate::wormhole::{Host, Status, Wormhole};
use Status::{Paused, Playing, Stopped};
use cliamp_plugin::{Frame, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::{env, fs, iter, path::Path, thread};

const GOLDEN: &str = "tests/data/frames.txt";
const TICK: f64 = 0.05; // seconds per cliamp tick

// Fake is a fake cliamp.
#[derive(Default)]
struct Fake {
    clock: f64, // s
    // What the clock moves on every look at it. 0 in all tests but one, so
    // it only moves when the test moves it, also during a draw.
    lag: f64,
}

impl Host for Fake {
    fn now(&mut self) -> f64 {
        self.clock += self.lag;
        self.clock
    }
}

// Harness is the plugin loaded into a fake cliamp.
struct Harness {
    host: Fake,
    wormhole: Wormhole,
    frame: u64,
}

// load starts the plugin. config is its section of config.toml.
fn load(config: Value) -> Harness {
    Harness {
        host: Fake::default(),
        wormhole: Wormhole::new(&Config::from(config)),
        frame: 0,
    }
}

#[derive(Clone, Copy, Debug)]
struct Tunnel {
    last_kick: f64,
    beat: f64,
    sure: f64,
    speed: f64,
    travel: f64,
}

impl PartialEq for Tunnel {
    // Bit for bit, so that two NEVERs or two NaNs are the same.
    fn eq(&self, other: &Tunnel) -> bool {
        let bits = |t: &Tunnel| t.values().map(f64::to_bits);
        bits(self) == bits(other)
    }
}

impl Tunnel {
    fn values(&self) -> [f64; 5] {
        [
            self.last_kick,
            self.beat,
            self.sure,
            self.speed,
            self.travel,
        ]
    }
}

impl Harness {
    fn draw(&mut self, bands: [f64; BANDS], rows: usize, cols: usize) -> String {
        self.wormhole
            .render(&mut self.host, &bands, self.frame, rows, cols)
            .to_string()
    }

    // tick advances the clock by dt and renders. Like in cliamp, the frame
    // number goes up unless playback is paused.
    fn tick(&mut self, bands: [f64; BANDS], rows: usize, cols: usize, dt: f64) -> String {
        self.host.clock += dt;
        if self.wormhole.status != Paused {
            self.frame += 1;
        }
        self.draw(bands, rows, cols)
    }

    // restart calls init, as cliamp does when the visualizer is selected again.
    fn restart(&mut self) {
        self.wormhole.init();
    }

    fn tunnel(&self) -> Tunnel {
        let s = &self.wormhole.s;
        Tunnel {
            last_kick: s.last_kick,
            beat: s.beat,
            sure: s.sure,
            speed: s.speed,
            travel: s.travel,
        }
    }
}

// music fakes the bands of a track at time sec: a kick on every beat, a
// snare on every other one, hats on the off-eighths. gain scales all of it.
//
// It sticks to libm, like the plugin: the golden frames depend on these
// numbers, and the float methods of std differ from one platform to the
// next.
fn music(bpm: f64, sec: f64, gain: f64) -> [f64; BANDS] {
    let beat = 60.0 / bpm;
    let since = |period: f64, offset: f64| libm::fmod(sec - offset + 100.0 * period, period);
    let kick = libm::exp(-since(beat, 0.0) / 0.08);
    let snare = libm::exp(-since(2.0 * beat, beat) / 0.06);
    let hat = libm::exp(-since(beat / 2.0, beat / 4.0) / 0.03);
    let swing = 0.85 + 0.15 * libm::sin(sec * 0.3);
    let tilt = 0.5 + 0.5 * libm::sin(sec * 0.11);
    let mut bands = [0.0; BANDS];
    for (i, band) in bands.iter_mut().enumerate() {
        let level = match i {
            0..3 => 0.3 + 0.55 * kick,
            3..6 => 0.25 + 0.5 * snare,
            _ => 0.15 + 0.2 * tilt + 0.45 * hat,
        };
        *band = f64::min(1.0, level * swing * gain);
    }
    bands
}

// plain returns a frame without its color codes.
fn plain(out: &str) -> String {
    let mut text = String::new();
    let mut rest = out;
    while let Some((before, after)) = rest.split_once("\x1b[") {
        text.push_str(before);
        let code = after.trim_start_matches(|c: char| c.is_ascii_digit() || c == ';');
        rest = match code.strip_prefix('m') {
            Some(behind) => behind,
            None => {
                text.push('\x1b');
                after
            }
        };
    }
    text + rest
}

// check_frame fails unless out is rows lines of cols Braille cells with
// nothing but color codes in between.
fn check_frame(out: &str, rows: usize, cols: usize) {
    let text = plain(out);
    let lines: Vec<&str> = text.split('\n').collect();
    assert!(lines.len() == rows, "{} lines, want {rows}", lines.len());
    for line in lines {
        let cells = line.chars().count();
        assert!(cells == cols, "line has {cells} cells, want {cols}");
        for cell in line.chars() {
            assert!(
                ('\u{2800}'..='\u{28FF}').contains(&cell),
                "{cell:?} in the frame, want only Braille"
            );
        }
    }
}

// dots counts the Braille dots that are set in a frame.
fn dots(out: &str) -> u32 {
    plain(out)
        .chars()
        .filter(|cell| ('\u{2800}'..='\u{28FF}').contains(cell))
        .map(|cell| (cell as u32 - 0x2800).count_ones())
        .sum()
}

#[test]
fn registers() {
    let meta: Value = include_str!("../plugin.json").parse().unwrap();
    for (key, want) in [("name", "Wormhole"), ("id", "wormhole")] {
        assert_eq!(meta[key], want, "{key}");
    }
    assert_eq!(meta["visualizer"], true, "visualizer");
    // The crate and the manifest each name the version.
    assert_eq!(meta["version"], env!("CARGO_PKG_VERSION"), "version");
    let permissions = &meta["permissions"];
    assert!(
        permissions.is_null() || permissions.as_array().is_some_and(Vec::is_empty),
        "permissions = {permissions}, want none"
    );
    let events = &meta["events"];
    assert!(
        events
            .as_array()
            .is_some_and(|events| events.contains(&json!("playback.state"))),
        "events = {events}, want playback.state among them"
    );
}

// The entry points, without a cliamp behind them: every host call fails, as
// most of them do in the diagnostic host.
#[test]
fn entry_points() {
    fn frame(number: u64, bands: &[f32]) -> Frame {
        Frame {
            rows: 10,
            cols: 80,
            number,
            bands: bands.to_vec(),
        }
    }
    fn text(out: Vec<u8>) -> String {
        String::from_utf8(out).unwrap()
    }
    // The plugin lives in its thread, so a new thread is a new instance.
    fn played(bands: Vec<f32>) -> String {
        let run = move || {
            let mut out = String::new();
            for number in 1..=40 {
                out = text(crate::draw(&frame(number, &bands)));
            }
            out
        };
        thread::spawn(run).join().unwrap()
    }

    // A frame may be the first call.
    check_frame(&text(crate::draw(&frame(1, &[0.5; BANDS]))), 10, 80);
    let init = crate::handle("vis.init", &json!({"rows": 10, "cols": 80}));
    assert_eq!(init, Ok(Value::Null), "vis.init");
    check_frame(&text(crate::draw(&frame(2, &[]))), 10, 80);

    let paused = crate::handle("playback.state", &json!({"status": "paused"}));
    assert_eq!(paused, Ok(Value::Null), "playback.state");
    let other = crate::handle("track.change", &json!({"title": "x"}));
    assert_eq!(other, Ok(Value::Null), "an event the plugin has no use for");

    // After a timeout cliamp starts the plugin again with the next event,
    // without vis.init. That event counts.
    let first = || {
        crate::handle("playback.state", &json!({"status": "paused"})).unwrap();
        crate::ACTIVE.with_borrow(|active| active.as_ref().map(|w| w.status))
    };
    let status = thread::spawn(first).join().unwrap();
    assert_eq!(status, Some(Paused), "an event as the first call");

    // A band that is no number counts as silent.
    let mut bands = vec![0.6_f32; BANDS];
    bands[3] = 0.0;
    let silent = played(bands.clone());
    bands[3] = f32::NAN;
    assert!(played(bands) == silent, "a NaN band changes the frame");
}

#[test]
fn fits_panel() {
    for (cols, rows) in [
        (1, 1),
        (2, 1),
        (3, 2),
        (13, 3),
        (40, 1),
        (76, 7),
        (140, 40),
        (300, 90),
    ] {
        let mut h = load(json!({}));
        for i in 0..60 {
            let out = h.tick(music(128.0, i as f64 * TICK, 1.0), rows, cols, TICK);
            check_frame(&out, rows, cols);
        }
    }
}

struct Step {
    status: Status,
    bands: [f64; BANDS],
}

// run turns the parts of a track into one step per cliamp tick. A part is
// its length in seconds, the status of the player and the gain of the music.
fn run(parts: &[(f64, Status, f64)]) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut sec = 0.0;
    for &(secs, status, gain) in parts {
        let end = sec + secs;
        while sec < end - 1e-9 {
            let mut bands = [0.0; BANDS];
            if status == Playing {
                bands = music(128.0, sec, gain);
            }
            steps.push(Step { status, bands });
            sec += TICK;
        }
    }
    steps
}

// scenes are short runs that together show every part of the tunnel.
fn scenes() -> BTreeMap<&'static str, Vec<Step>> {
    BTreeMap::from([
        ("silence", run(&[(1.0, Playing, 0.0)])),
        ("music", run(&[(15.0, Playing, 1.0)])),
        ("drop", run(&[(6.0, Playing, 0.25), (6.0, Playing, 1.0)])),
        (
            "breaks",
            run(&[
                (5.0, Playing, 1.0),
                (1.5, Paused, 0.0),
                (3.0, Playing, 1.0),
                (1.0, Stopped, 0.0),
                (3.0, Playing, 1.0),
                (1.5, Playing, 0.0),
                (2.0, Playing, 1.0),
            ]),
        ),
    ])
}

const SIZES: [(usize, usize); 4] = [(13, 3), (40, 1), (76, 7), (140, 40)];

// play_scene runs a scene on a fresh plugin and hands each frame to seen.
fn play_scene(steps: &[Step], rows: usize, cols: usize, mut seen: impl FnMut(&str)) {
    let mut h = load(json!({}));
    for s in steps {
        h.wormhole.status = s.status;
        seen(&h.tick(s.bands, rows, cols, TICK));
    }
}

// Golden test: one hash per scene and panel size. Run with UPDATE=1 after a
// change that is meant to alter the picture.
#[test]
fn frames() {
    let update = env::var_os("UPDATE").is_some();
    let golden = fs::read_to_string(GOLDEN).unwrap_or_default();
    let want: HashMap<&str, &str> = golden
        .lines()
        .filter_map(|line| line.split_once(": "))
        .collect();

    let mut recorded = String::new();
    let mut wrong = String::new();
    for (name, steps) in scenes() {
        for (cols, rows) in SIZES {
            let key = format!("{name} {cols}x{rows}");
            // FNV-1a over the frames, each followed by a 0.
            let mut sum: u64 = 0xcbf29ce484222325;
            play_scene(&steps, rows, cols, |out| {
                for byte in out.bytes().chain(iter::once(0)) {
                    sum = (sum ^ u64::from(byte)).wrapping_mul(0x100000001b3);
                }
            });
            let got = format!("{sum:016x}");
            writeln!(recorded, "{key}: {got}").unwrap();
            let want = want.get(key.as_str()).copied().unwrap_or("none");
            if got != want {
                writeln!(wrong, "{key}: hash {got}, want {want}").unwrap();
            }
        }
    }
    if update {
        fs::create_dir_all(Path::new(GOLDEN).parent().unwrap()).unwrap();
        fs::write(GOLDEN, recorded).unwrap();
    } else {
        assert!(wrong.is_empty(), "\n{wrong}");
    }
}

// dump writes every frame of the scenes to $DUMP/<scene>_<cols>x<rows>.txt,
// frames separated by a line "\0--", to compare them with the Lua plugin.
// Run with DUMP=dir cargo test dump -- --ignored.
#[test]
#[ignore]
fn dump() {
    let dir = env::var_os("DUMP").expect("DUMP names the directory to write to");
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    for (name, steps) in scenes() {
        for (cols, rows) in SIZES {
            let mut frames = Vec::new();
            play_scene(&steps, rows, cols, |out| frames.push(out.to_string()));
            let file = dir.join(format!("{name}_{cols}x{rows}.txt"));
            fs::write(file, frames.join("\n\0--\n")).unwrap();
        }
    }
}

// With a steady kick the tunnel flies one ring per beat: a tenth of a lap.
#[test]
fn follows_tempo() {
    for bpm in [96.0, 120.0, 128.0, 150.0, 174.0] {
        let mut h = load(json!({}));
        let (mut mean, mut n) = (0.0, 0.0);
        for i in 0..400 {
            h.tick(music(bpm, i as f64 * TICK, 1.0), 7, 76, TICK);
            if i >= 200 {
                mean += h.tunnel().speed;
                n += 1.0;
            }
        }
        let state = h.tunnel();
        let (got, want) = (mean / n, bpm / 60.0 / 10.0);
        assert!(
            state.sure == 1.0 && (got - want).abs() <= 0.03 * want,
            "{bpm} BPM: speed {got:.4} laps/s, tempo sure {:.2}, beat {:.3} s; \
             want speed {want:.4} and sure 1",
            state.sure,
            state.beat
        );
    }
}

// init resets everything: afterwards the plugin behaves like a fresh one.
#[test]
fn restart() {
    let (mut used, mut fresh) = (load(json!({})), load(json!({})));
    for i in 0..300 {
        used.tick(music(150.0, i as f64 * TICK, 1.0), 7, 76, TICK);
    }
    used.restart();
    for i in 0..240 {
        let bands = music(128.0, i as f64 * TICK, 1.0);
        used.tick(bands, 7, 76, TICK);
        fresh.tick(bands, 7, 76, TICK);
        let (a, b) = (used.tunnel(), fresh.tunnel());
        assert!(
            a == b,
            "tick {i} after init: {a:?}, a fresh plugin has {b:?}"
        );
    }
}

#[test]
fn pause_and_stop() {
    fn play(h: &mut Harness, secs: f64) {
        let mut i = 0.0;
        while i * TICK < secs {
            h.tick(music(128.0, h.host.clock, 1.0), 7, 76, TICK);
            i += 1.0;
        }
    }
    let silence = [0.0; BANDS];
    let mut h = load(json!({}));
    play(&mut h, 4.0);
    assert!(h.tunnel().speed != 0.0, "the tunnel does not fly");

    // A pause eases the tunnel to rest. cliamp holds the frame number.
    h.wormhole.status = Paused;
    let before = h.tunnel().speed;
    h.tick(silence, 7, 76, TICK);
    let speed = h.tunnel().speed;
    assert!(
        speed != 0.0 && speed < before,
        "speed {speed:.3} one tick into the pause, from {before:.3}"
    );
    for _ in 0..60 {
        h.tick(silence, 7, 76, TICK);
    }
    let rest = h.tunnel();
    let still = h.tick(silence, 7, 76, TICK);
    for _ in 0..5 {
        assert!(
            h.tick(silence, 7, 76, TICK) == still,
            "the tunnel moves at rest"
        );
    }
    let now = h.tunnel();
    assert!(
        rest.speed == 0.0 && now.travel == rest.travel,
        "speed {:.3}, flew {:.4} laps at rest",
        rest.speed,
        now.travel - rest.travel
    );

    // A stop halts it right away.
    h.wormhole.status = Playing;
    play(&mut h, 3.0);
    h.wormhole.status = Stopped;
    h.tick(silence, 7, 76, TICK);
    let speed = h.tunnel().speed;
    assert!(speed == 0.0, "speed {speed:.3} after a stop");
}

#[test]
fn config() {
    for (name, config, dim) in [
        ("defaults", json!({}), "\x1b[37m"),
        (
            "index",
            json!({"dim": "8", "text": "15", "beat": "200", "hot": "1"}),
            "\x1b[90m",
        ),
        ("hex", json!({"dim": "#102030"}), "\x1b[38;2;16;32;48m"),
        (
            "hex without #",
            json!({"dim": "102030"}),
            "\x1b[38;2;16;32;48m",
        ),
        (
            "comment after the value",
            json!({"dim": "244  # gray"}),
            "\x1b[38;5;244m",
        ),
        (
            "junk",
            json!({"dim": "abc", "text": "#12", "beat": "-5", "hot": ""}),
            "\x1b[37m",
        ),
        (
            "too big",
            json!({"dim": "70000", "text": "99999999999"}),
            "\x1b[38;5;255m",
        ),
        (
            "escape codes",
            json!({"dim": "7\x1b]0;x\x07", "text": "#ffffff\x1b[2J"}),
            "\x1b[37m",
        ),
    ] {
        let mut h = load(config);
        let mut out = String::new();
        for i in 0..60 {
            out = h.tick(music(128.0, i as f64 * TICK, 1.0), 7, 76, TICK);
        }
        assert!(out.contains(dim), "{name}: no {dim:?} in the frame");
        check_frame(&out, 7, 76);
    }
}

// cliamp v2.4.0 can tick every 16 ms. The plugin should still draw at most
// once per 40 ms and hear the same kicks.
#[test]
fn fast_ticks() {
    fn run(dt: f64) -> (usize, usize) {
        let mut h = load(json!({}));
        let (mut kicks, mut draws) = (0, 0);
        let (mut last, mut last_kick) = (String::new(), 0.0);
        let mut i = 0.0;
        while i * dt < 20.0 {
            let out = h.tick(music(128.0, i * dt, 1.0), 7, 76, dt);
            if out != last {
                draws += 1;
            }
            last = out;
            let at = h.tunnel().last_kick;
            if at != last_kick && at > 0.0 {
                kicks += 1;
            }
            last_kick = at;
            i += 1.0;
        }
        (kicks, draws)
    }
    let (kicks, _) = run(TICK);
    let (fast, draws) = run(0.016);
    assert!(
        draws <= 500 + 2,
        "{draws} draws in 20 s, want at most one per 40 ms"
    );
    assert!(
        fast.abs_diff(kicks) <= 2,
        "{fast} kicks at 16 ms ticks, {kicks} at 50 ms"
    );
}

// Five minutes of music: no NaN or Inf anywhere, and the tempo stays locked.
#[test]
fn long_run() {
    let mut h = load(json!({}));
    for i in 0..6000 {
        let out = h.tick(music(128.0, i as f64 * TICK, 1.0), 3, 20, TICK);
        check_frame(&out, 3, 20);
    }
    let state = h.tunnel();
    for v in [state.beat, state.sure, state.speed, state.travel] {
        assert!(v.is_finite(), "{state:?}");
    }
    assert!(
        state.sure == 1.0 && state.travel >= 50.0,
        "after five minutes: {state:?}"
    );
}

// The clock of the tests stands still during a draw, so they all get the
// full picture. Draws that take 40 ms have to cost detail, or cliamp closes
// the plugin, and quick ones bring it back. render looks at the clock before
// and after a draw, so with lag every draw takes that long.
#[test]
fn slow_draws_cost_detail() {
    fn play(h: &mut Harness, lag: f64) -> u32 {
        h.host.lag = lag;
        let mut out = String::new();
        for _ in 0..20 {
            out = h.tick(music(128.0, h.host.clock, 1.0), 40, 140, TICK);
            check_frame(&out, 40, 140);
            let coarse = h.wormhole.canvas.coarse;
            assert!((1..=MAX_COARSE).contains(&coarse), "coarse {coarse}");
        }
        dots(&out)
    }
    let mut h = load(json!({}));
    let full = play(&mut h, 0.0);
    assert!(h.wormhole.canvas.coarse == 1, "a quick draw loses detail");
    let coarse = play(&mut h, 0.04);
    let level = h.wormhole.canvas.coarse;
    assert!(
        level == MAX_COARSE && coarse < full,
        "coarse {level} after slow draws, {coarse} dots from {full}"
    );
    let back = play(&mut h, 0.0);
    let level = h.wormhole.canvas.coarse;
    assert!(
        level == 1 && back > coarse,
        "coarse {level} after quick draws, {back} dots from {coarse}"
    );
}

// A frame that takes too long closes the plugin before it can learn to set
// fewer dots, so a huge panel starts coarse and stays at least that coarse.
#[test]
fn huge_panels_start_coarse() {
    let mut h = load(json!({}));
    for (cols, rows, least) in [
        (140, 40, 1),
        (300, 90, 1),
        (600, 200, 2),
        (1024, 1024, MAX_COARSE),
    ] {
        for _ in 0..10 {
            h.tick(music(128.0, h.host.clock, 1.0), rows, cols, TICK);
        }
        let coarse = h.wormhole.canvas.coarse;
        assert_eq!(
            coarse, least,
            "coarse {coarse} at {cols}x{rows}, want {least}"
        );
    }
}

// The setup form shows the colors the plugin uses without a config.
#[test]
fn setup_defaults() {
    let setup: Value = include_str!("../setup.json").parse().unwrap();
    let fields = setup["fields"].as_object().unwrap();
    let mut defaults = json!({});
    for (key, field) in fields {
        defaults[key] = field["default"].clone();
    }
    let meta: Value = include_str!("../plugin.json").parse().unwrap();
    let keys: Vec<&str> = meta["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["key"].as_str().unwrap())
        .collect();
    let mut set: Vec<&str> = fields.keys().map(String::as_str).collect();
    set.sort_unstable();
    let mut want = keys.clone();
    want.sort_unstable();
    assert_eq!(set, want, "setup.json fields");

    let run = |config: Value| {
        let mut h = load(config);
        let mut out = String::new();
        for i in 0..60 {
            out = h.tick(music(128.0, i as f64 * TICK, 1.0), 7, 76, TICK);
        }
        out
    };
    assert!(run(defaults) == run(json!({})), "the defaults differ");
}
