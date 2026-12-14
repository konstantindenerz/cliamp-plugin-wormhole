# cliamp-plugin-wormhole

A wireframe tunnel visualizer for [cliamp](https://github.com/bjarneo/cliamp), drawn in Braille dots.

![The tunnel in full screen](assets/demo.gif)

Rings leave the mouth in the middle and grow past the edges. With a steady beat one ring leaves per kick; without one the tunnel cruises. A kick sends a shock wave down the tunnel, a snare rocks the wall, a hi-hat throws sparks, and a sudden jump in energy starts a short warp. The wall bulges where the music was loud, bass at the bottom and treble at the top, and its cross-section moves between circle, hexagon, square and star with the tone of the track.

## Requirements

- cliamp 3 or newer, which runs plugins as WebAssembly.
- A terminal font with the Braille block (U+2800 to U+28FF).

## Install

```sh
cliamp plugins install konstantindenerz/cliamp-plugin-wormhole
```

Start cliamp and press `v` until you reach `Wormhole`, or pick it with `Ctrl+V`. Press `V` for full screen. To start with it, set `visualizer = "Wormhole"` in `config.toml`.

The command installs `wormhole.wasm` from this repository, so you don't need Rust. The plugin asks for no permissions. To uninstall:

```sh
cliamp plugins remove wormhole
```

### cliamp 2

cliamp 2 runs Lua plugins, and there the same command installs `wormhole.lua`. That is version 1.1.0 of the plugin. It stays in the repository for as long as cliamp 2 is around, but it gets no new features. The tag gets you the same file even once it is gone from the repository:

```sh
cliamp plugins install konstantindenerz/cliamp-plugin-wormhole@v1.1.0
```

cliamp 3 ignores the Lua file. After the update, run the install command again. Your settings carry over, and you can delete `~/.config/cliamp/plugins/wormhole.lua`.

## Configuration

The plugin needs no configuration. `cliamp setup wormhole` has a form for the four colors. These are the optional keys of `~/.config/cliamp/config.toml`, with their defaults:

```toml
[plugins.wormhole]
# Colors: a palette index (0-255) or "#rrggbb", the # may be left out.
# Wall and far rings, near rings, kick waves, hard hits.
dim = 7
text = 15
beat = 11
hot = 9
```

The default colors are the gray, white, yellow and red of your terminal, so the tunnel follows the terminal theme. It does not follow the cliamp theme.

## Notes

- The beat sync uses the sound as it plays, which cliamp hands to plugins since [bjarneo/cliamp#738](https://github.com/bjarneo/cliamp/pull/738). The tunnel locks to the beat after a few kicks.
- cliamp gives a plugin 50 ms for a frame and closes it when a frame takes longer. The tunnel then stands still until the next player event, which comes within a second during playback, starts it again. A full-screen frame at 140x40 takes well under a millisecond on an Apple M-series CPU. If frames get slow anyway, and on very large panels from the start, the plugin sets fewer dots per ring to keep up.
- While playback is paused the tunnel eases to a stop. Silence stops it too.

## Development

The plugin is a Rust crate that compiles to WebAssembly. Besides Rust you need the CLI of cliamp 3, which puts `plugin.json` and `setup.json` into the `.wasm` file:

```sh
make check    # tests, then build wormhole.wasm and run it in the diagnostic host of cliamp
make install
```

rustup installs the toolchain and the WebAssembly target that `rust-toolchain.toml` names. `make CLIAMP=/path/to/cliamp check` uses a cliamp that is not on the `PATH`.

`wormhole.wasm` in the repository root is the file `cliamp plugins install` downloads, so it is committed with every release. cliamp wants a new approval for every new build. `sdk/` is the Rust SDK that `cliamp plugins new` generates. Errors end up in `~/.config/cliamp/plugins.log`, and `cliamp plugins logs wormhole` shows the recent ones.

The tests run the plugin natively against a fake of the cliamp host:

```sh
cargo test
```

After a change that is meant to alter the picture, `UPDATE=1 cargo test frames` records the frame hashes in `tests/data/frames.txt` again. The plugin takes sine, exponential and the like from the `libm` crate instead of the system, so the hashes are the same on every CPU and in the Wasm build.

## License

MIT
