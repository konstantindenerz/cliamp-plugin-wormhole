//! Wormhole: a wireframe tunnel in Braille dots. Rings leave the mouth in
//! the middle, one per kick when the beat is steady, and grow past the
//! edges. Kick, snare and hi-hat each set off an effect.
mod color;
mod draw;
mod music;
mod state;
#[cfg(test)]
mod tests;
mod wormhole;

use cliamp_plugin::{Frame, Reply, Value, call, json, plugin};
use color::Config;
use state::BANDS;
use std::cell::{Cell, RefCell};
use wormhole::{FRAME, Host, Status, Wormhole};

thread_local! {
    static ACTIVE: RefCell<Option<Wormhole>> = const { RefCell::new(None) };
    static LAST_FRAME: Cell<u64> = const { Cell::new(0) };
}

struct Cliamp;

impl Host for Cliamp {
    fn now(&mut self) -> f64 {
        // The diagnostic host has no clock. Count the frames there.
        match call("time", json!({})).ok().and_then(|t| t.as_f64()) {
            Some(ms) => ms / 1000.0,
            None => LAST_FRAME.get() as f64 * FRAME,
        }
    }
}

fn read_status(player: &Value) -> Option<Status> {
    match player["status"].as_str()? {
        "playing" => Some(Status::Playing),
        "paused" => Some(Status::Paused),
        "stopped" => Some(Status::Stopped),
        _ => None,
    }
}

// After a frame that took too long cliamp closes the instance and starts a
// new one with the next event, without vis.init. So whichever call comes
// first reads the config and the player status. A failed host call leaves
// the defaults.
fn start() -> Wormhole {
    let config = call("config", json!({})).unwrap_or(Value::Null);
    let mut wormhole = Wormhole::new(&Config::from(config));
    let player = call("player.get", json!({})).ok();
    if let Some(status) = player.as_ref().and_then(read_status) {
        wormhole.status = status;
    }
    wormhole
}

fn handle(method: &str, params: &Value) -> Reply {
    ACTIVE.with_borrow_mut(|active| {
        let wormhole = active.get_or_insert_with(start);
        match method {
            "vis.init" => wormhole.init(),
            "playback.state" => {
                if let Some(status) = read_status(params) {
                    wormhole.status = status;
                }
            }
            _ => {}
        }
        Ok(Value::Null)
    })
}

fn draw(frame: &Frame) -> Vec<u8> {
    LAST_FRAME.set(frame.number);
    let mut bands = [0.0; BANDS];
    for (band, level) in bands.iter_mut().zip(&frame.bands) {
        // A band that is not a number would spoil the tunnel until the
        // visualizer is selected again, so it counts as 0.
        if level.is_finite() {
            *band = *level as f64;
        }
    }
    ACTIVE.with_borrow_mut(|active| {
        active
            .get_or_insert_with(start)
            .render(&mut Cliamp, &bands, frame.number, frame.rows, frame.cols)
            .as_bytes()
            .to_vec()
    })
}

plugin!(handle, draw);
