# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

ClAI is a headless polygon mesh modeller for AI agents, written in Rust. Agents drive it over MCP by sending Luau scripts. The spec is `Specs/specs.md` (German).

## Working rules

- `PLAN.md` in the project root holds the milestones and tasks. It is git-ignored on purpose, so it exists only on the maintainer's machine. Never commit it.
- **After each finished task, tick its box in `PLAN.md` (`[x]`) before starting the next one.** Tick only when the task is implemented and its tests pass.
- Stop after each milestone, give the user short test instructions and wait for their go-ahead.
- Code, comments, documentation, commit messages and the agent skill are in English. Chat with the user is in German.
- Each milestone updates `README.md`, `Doc/` and the skill in `skills/clai/` along with the code.

## Git

- One branch (`m<number>-<name>`) and one pull request per milestone, one commit and push per finished task. The pull request starts as a draft.
- Merge into `main` only with green CI and after the user has tested the milestone. Then tag `v<version>`.
- The repository is public. Before pushing, check that commits contain no private data, local paths or secrets, and that the author address is the GitHub noreply address set in the local Git config.

## Commands

```sh
cargo build --workspace
cargo run -p clai -- --help
cargo run -p clai -- doctor             # runs every bundled library and the graphics adapter once
cargo test --workspace
cargo test -p clai-mesh                 # one crate
cargo test -p clai-mesh name_of_test    # one test, matched by substring
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
```

Building needs a C++ compiler, CMake and Git, because native libraries are compiled from source and linked statically. The first build needs internet access. On Windows, `.cargo/config.toml` and `cmake/runtime.cmake` link the C++ runtime statically; new native dependencies must follow this, or linking fails with runtime mismatches.

`unsafe` is denied in the workspace. Only wrapper crates for native code, such as `clai-xatlas`, may allow it.

## Architecture

A Cargo workspace under `crates/`. Dependencies point downwards only:

| Crate | Role |
|---|---|
| `clai` | Binary: command line and MCP server |
| `clai-script` | Luau host, API registry, embedded Luau library |
| `clai-render` | wgpu renderer for headless images and the preview window |
| `clai-io` | Importers, exporters, `.clai` project format |
| `clai-texture`, `clai-uv` | Materials, layers and baking; unwrapping and packing |
| `clai-xatlas` | Wrapper around the vendored xatlas C++ source |
| `clai-scene` | Nodes, instances, materials, undo history |
| `clai-mesh` | Half-edge kernel, attributes, tags, selections, operations, analysis |

The crates are filled milestone by milestone, so some may still be stubs.

Design decisions that span several crates:

- **Tags instead of indices.** Agents cannot guess face numbers. Primitives name their faces, operations tag their results, and every operation must carry tags and attributes over to the new geometry.
- **Scripts are transactions.** A script either succeeds or leaves the scene unchanged. Undo and checkpoints use the same copy-on-write snapshots.
- **One API registry.** The Rust definition of a script function also produces its `docs` entry, `Doc/api.md`, parameter checks and error hints. Do not document functions by hand anywhere else.
- **Token budgets are tested.** All MCP tool definitions together stay within 1,500 tokens and a normal `run` reply within 100. Replies list only what changed.
- **The main thread belongs to the preview window** (macOS requires this). MCP runs on its own thread, and the window is created only on request so that machines without a display work.
- **Sandbox.** Scripts have time and memory limits and reach files only through ClAI's own functions, inside allowed directories.
- **Conventions:** right-handed, Y up, +Z front, metres, `f64` positions in the kernel. Conversion happens in `clai-io`.
- **Animation comes later.** Keep node transforms as translation, rotation and scale, and keep attribute layers generic enough for joints and weights.

Dependencies must have a permissive license compatible with `MIT OR Apache-2.0`. CI checks this with `cargo-deny` and `deny.toml`.
