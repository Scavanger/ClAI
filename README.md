# ClAI

A headless polygon mesh modeller for AI agents, written in Rust. The name plays on *clay* and *AI*.

ClAI lets an agent model, UV-unwrap and texture 3D assets for games, renders and video through a small built-in MCP interface. It has no graphical interface apart from an optional window to look at models.

![A sci-fi supply box with rounded corners, latches, vents and a display, rendered by ClAI](Doc/images/scifi-box.png)

> **Status:** early development. Agents can build models from basic shapes and from outlines (plates with holes, pipes, turned parts and lofts), edit them with tools such as bevel, extrude and loop cut, combine them with booleans, mirror and repeat them, round them by subdivision, add ready-made parts such as bolts, gears and vents, lay details onto round surfaces, look at them and export them. For buildings there are walls with windows and doors, floors, stairs, railings, roofs, columns and mouldings, modular kits on a grid, and terrain with rocks and plants spread over it. ClAI finds and repairs faults of meshes, names floating parts and compares the model with expected values and with reference images. It reads and writes the common file formats in the way that Blender, Maya and game engines expect, and exports levels of detail and collision hulls. It unwraps surfaces with seams where nobody looks, unrolls round bodies exactly, and projects textures that repeat. A preview window shows the model while the agent works. Packing of several objects into one texture and the textures themselves follow.

## Goals

- Few MCP tools and short replies, so agents spend tokens on modelling instead of overhead
- Modelling, UV unwrapping and texturing in one self-contained binary
- Import and export of glTF/GLB, OBJ, STL, PLY, FBX, USD, 3MF and DAE
- Windows, Linux and macOS

NURBS and CAD features are out of scope.

## Usage with an agent

```sh
claude mcp add --scope user clai -- clai mcp    # registers ClAI in Claude Code
clai skill --out ~/.claude/skills               # teaches Claude how to use it
```

Then ask for a model, for example: *Build a wooden stool with ClAI, show it to me and export it as stool.glb.* Ask the agent to open the preview if you want to watch it work. The [setup guide](Doc/mcp.md) covers other clients, the preview window and all options.

| Tool | Purpose |
|---|---|
| `run` | Runs a script that edits the scene, and shows the result on request |
| `view` | Renders one image with one or more labelled views, as clay, wireframe, tags, normals or with a checker pattern, as UV layout, also cut open, next to an earlier state or compared with a reference image |
| `inspect` | Lists the objects or measures one of them, and names faults of their meshes |
| `docs` | Short reference that names all script functions, or details of some |
| `session` | Undo, redo, checkpoints, `.clai` project files and the preview window |

## Scripts

Models are built with [Luau](https://luau.org) scripts. They also run without an agent:

```lua
local crate = box("crate", {1, 0.6, 0.6, anchor = "bottom"})
-- A recessed panel at the front, then rounded edges everywhere
crate:faces("front"):inset(0.08):extrude(-0.03):tag("panel")
crate:edges({sharp = 30}):bevel(0.01, {seg = 4})
export("crate.glb")
```

```sh
clai run crate.luau     # runs the script and writes crate.glb
clai view crate.glb     # shows it in a window, and again after each change
clai docs               # short reference that names all script functions
clai docs box           # explains one of them, or a topic such as deform
```

- Scripts run in a sandbox. They can only use files in the working directory and in directories added with `--allow`, and they are stopped after 30 seconds unless `--time-limit` says otherwise.
- A script that fails writes no files. The message names the line and what was expected.
- Files can be imported and exported as glTF (`.glb`, `.gltf`), OBJ, FBX, USD, DAE, STL, PLY and 3MF, with the axes and the unit that Blender, Maya, Unity, Godot or Unreal expect.
- Larger examples: [a sci-fi box](examples/scifi_box.luau) (see the image above), [a house in a landscape](examples/house.luau) (below), [a modular wall kit](examples/wall_kit.luau), [a lighthouse](examples/lighthouse.luau), [a well](examples/well.luau), [a bracket with drilled holes](examples/bracket.luau), [a garden cart](examples/cart.luau), [a kettle](examples/kettle.luau), [a mailbox written for four programs](examples/mailbox.luau), [a hydrant with levels of detail and collision hulls](examples/hydrant.luau) (below), [a motor with gears](examples/gearmotor.luau) (below), [a fireplace with repeating textures](examples/fireplace.luau), [a chair](examples/chair.luau) and [a crate](examples/crate.luau) (below).

![A small house with a porch, a picket fence and stepping stones on hilly ground between firs, rendered by ClAI](Doc/images/house.png)

![A motor with a pair of gears, a name plate on its round body and a cable, rendered by ClAI](Doc/images/gearmotor.png)

![A hydrant with 9,556 triangles, its three levels of detail with 4,776, 1,910 and 476 triangles, and its six collision hulls, rendered by ClAI](Doc/images/hydrant.png)

![A chair with rounded edges and a crate with iron corners, rendered by ClAI](Doc/images/chair-and-crate.png)

![The crate with a checker pattern whose squares are even everywhere, and the islands of its texture, rendered by ClAI](Doc/images/crate-uv.png)

## Building

You need Rust (the version in `rust-toolchain.toml` is installed automatically by rustup), a C++ compiler, CMake and Git. The first build downloads and compiles the native libraries, so it needs internet access and takes a few minutes.

```sh
cargo build --release
cargo run --release -p clai -- doctor
```

`clai doctor` runs each bundled library once and opens the graphics adapter. All lines should start with `ok`. On Linux without a graphics card, install a software Vulkan driver such as Mesa's lavapipe (`mesa-vulkan-drivers` on Debian and Ubuntu).

## Documentation

- [Setup for MCP clients](Doc/mcp.md)
- [Requirements](Doc/requirements.md)
- [Architecture](Doc/architecture.md)
- [Script reference](Doc/api.md)
- [File formats](Doc/formats.md)

**Coding agents:** read [Doc/Agents/AGENTS.md](Doc/Agents/AGENTS.md) before you change anything in this repository.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. The file `THIRD-PARTY-LICENSES.txt` in each release archive lists the libraries in the program with their licenses.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
