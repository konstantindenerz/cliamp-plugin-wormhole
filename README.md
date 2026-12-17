# cliamp-plugin-wormhole

A wireframe tunnel visualizer for [cliamp](https://github.com/bjarneo/cliamp), drawn in Braille dots.

![The tunnel in full screen](assets/demo.gif)

## Features

- Rings fly out of the middle, one per kick once the beat is steady
- A kick sends a shock wave down the tunnel
- A snare rocks the wall, a hi-hat throws sparks
- A sudden jump in energy starts a short warp
- The wall bulges where the music is loud, bass at the bottom and treble at the top
- The cross-section moves between circle, hexagon, square and star
- It uses the colors of your terminal, or your own

## Requirements

- cliamp 3 or newer
- A font with Braille characters

## Install

```sh
cliamp plugins install konstantindenerz/cliamp-plugin-wormhole
```

This downloads the prebuilt `wormhole.wasm`, no Rust needed. The plugin asks for no permissions. Remove it with `cliamp plugins remove wormhole`.

cliamp 2 runs Lua plugins. For it there is version 1.1.0, which gets no new features:

```sh
cliamp plugins install konstantindenerz/cliamp-plugin-wormhole@v1.1.0
```

## Usage

| Key      | Action            |
| -------- | ----------------- |
| `v`      | Next visualizer   |
| `Ctrl+V` | Pick a visualizer |
| `V`      | Full screen       |

Press `v` until you get to `Wormhole`. To start with it, set `visualizer = "Wormhole"` in `~/.config/cliamp/config.toml`.

## Configuration

Run `cliamp setup wormhole`, or edit `~/.config/cliamp/config.toml`:

```toml
[plugins.wormhole]
dim = 7    # wall and far rings
text = 15  # near rings
beat = 11  # kick waves
hot = 9    # hard hits and warp stars
```

A color is a palette index (0-255) or a hex value like `"#ff0000"`. The defaults are the gray, white, yellow and red of your terminal, so the tunnel follows the terminal theme and not the cliamp theme.

## Building

You need Rust and the cliamp 3 CLI.

```sh
cargo test
make check     # tests, build wormhole.wasm, run it in the cliamp test host
make install
```

If a change alters the picture, `UPDATE=1 cargo test frames` records the frame hashes again. Errors go to `~/.config/cliamp/plugins.log`.

## License

MIT
