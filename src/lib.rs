//! Wormhole: a wireframe tunnel in Braille dots. Rings leave the mouth in
//! the middle, one per kick when the beat is steady, and grow past the
//! edges. Kick, snare and hi-hat each set off an effect.
#[allow(dead_code)]
mod color;
#[allow(dead_code)]
mod draw;
#[allow(dead_code)]
mod music;
#[allow(dead_code)]
mod state;

use cliamp_plugin::{Frame, Reply, Value, plugin};

fn handle(_: &str, _: &Value) -> Reply {
    Ok(Value::Null)
}

// A frame of blank Braille cells until the tunnel is ported.
fn draw(frame: &Frame) -> Vec<u8> {
    let row = "\u{2800}".repeat(frame.cols);
    vec![row; frame.rows].join("\n").into_bytes()
}

plugin!(handle, draw);
