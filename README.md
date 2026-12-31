# ClAI

A headless polygon mesh modeller for AI agents, written in Rust. The name plays on *clay* and *AI*.

ClAI lets an agent model, UV-unwrap and texture 3D assets for games, renders and video through a small built-in MCP interface. It has no graphical interface apart from an optional preview window.

> **Status:** early development. There is nothing usable yet.

## Goals

- Few MCP tools and short replies, so agents spend tokens on modelling instead of overhead
- Modelling, UV unwrapping and texturing in one self-contained binary
- Import and export of glTF/GLB, OBJ, STL, PLY, FBX, USD, 3MF and DAE
- Windows, Linux and macOS

NURBS and CAD features are out of scope.

## Building

You need Rust (the version in `rust-toolchain.toml` is installed automatically by rustup), a C++ compiler, CMake and Git. The first build downloads and compiles the native libraries, so it needs internet access and takes a few minutes.

```sh
cargo build --release
cargo run --release -p clai -- doctor
```

`clai doctor` runs each bundled library once and opens the graphics adapter. All lines should start with `ok`. On Linux without a graphics card, install a software Vulkan driver such as Mesa's lavapipe (`mesa-vulkan-drivers` on Debian and Ubuntu).

## Documentation

- [Requirements](Doc/requirements.md)
- [Architecture](Doc/architecture.md)
- [Script reference](Doc/api.md)

**Coding agents:** read [Doc/Agents/AGENTS.md](Doc/Agents/AGENTS.md) before you change anything in this repository.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
