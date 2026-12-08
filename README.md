# Animal Crossing PC Port (Rust)

[English](README.md) · [Español](README.es.md) · [简体中文](README.zh-CN.md) · [Русский](README.ru.md)

An experimental, source-only PC port of **Animal Crossing for GameCube (USA, GAFE01, revision 0)**. It statically recompiles PowerPC code to Rust and uses Bevy for the desktop presentation layer. This is an unofficial community project and is not affiliated with Nintendo.

> You must provide your own legally obtained compatible game disc image. This repository and its ZIP contain no game image, extracted game data, save files, or built game executable.

## Project status

This fork is experimental. Its settings UI, desktop input, rendering options, and parts of the runtime have been extended, but full-game behavior and visual parity have not been verified.

| Feature | Status |
|---|---|
| Forest-green settings menu, settings persistence, keyboard/gamepad/mouse navigation | Implemented; see [settings guide](docs/settings.md) |
| Widescreen framing, camera zoom, internal resolution, presentation limits | Implemented; visual validation remains with the user |
| Always-fast dialogue text | Implemented as an optional setting; off by default |
| HD texture replacement | Dolphin-style DDS pack support; use content compatible with vanilla GAFE01 |
| Local split-screen | Experimental two-panel observer view of one game session; there is no second playable resident |
| Online play / dedicated server | Not implemented in the game; the protocol and localhost simulation are prototypes only |
| Borderless acres, in-game full mouse support, chat, town picker | Planned or deferred |

Bevy supports per-camera viewports, but this port's custom GX render pass currently presents an observer panel rather than a second independent game camera/resident. See [split-screen status](docs/prototipo-pantalla-dividida.md). The multiplayer design is documented in [protocol](docs/multiplayer-protocol.md) and [networking](docs/multiplayer-networking.md); neither is a playable network mode.

## Build from source

A clean checkout omits generated recompilation crates and files. The build process extracts and analyzes data from your own disc, generates the Rust crates and manifests locally, then compiles the port. Follow the platform-specific [build guide](docs/compilar.md).

The documented pipeline requires Python 3, Rust via rustup, JDK 21, Ghidra 12.1.4 with the GameCube Loader extension, and platform build dependencies. After the extraction and generation steps, build with:

```sh
cd rust
cargo build --locked -p ac-bevy
```

Run the generated `ac-bevy` executable with the path to your compatible disc image. The launcher can also find a disc or open a file picker. Do not copy a game image into a public repository or release archive.

## Distribution contents

The GitHub-ready source package contains handwritten runtime code, build tools, curated metadata, documentation, and the Cargo lockfile. It excludes executables, `target/` and `dist/` build outputs, disc images, extracted or generated game code/data, memory-card saves, user settings, and local logs. Generated artifacts must be produced from the user's own disc as described in the build guide.

## Documentation

- [Build instructions](docs/compilar.md)
- [Settings and controls](docs/settings.md)
- [Split-screen prototype and limits](docs/prototipo-pantalla-dividida.md)
- [Borderless-acres portability analysis](docs/borderless-acres-portability.md)
- [Multiplayer protocol](docs/multiplayer-protocol.md) and [networking design](docs/multiplayer-networking.md)
- [Dolphin-compatible texture packs](textures/packs/4k/README.md)
- [Upstream project](docs/upstream.md)

## License and attribution

This fork retains the upstream **GNU GPL v2** license; see [LICENSE](LICENSE). Credits for the original port and decompilation work are documented by the [upstream project](https://github.com/LeftInWalmart/AnimalCrossingRustPort). Animal Crossing and related game assets are owned by Nintendo and are not included here.
