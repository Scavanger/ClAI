# Architecture

ClAI is a Cargo workspace under `crates/`. Dependencies point downwards only:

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

The crates are filled step by step, so some are still stubs. The decisions below apply to all of them.

- **Scripts instead of many tools.** Agents send Luau scripts through a small number of MCP tools. Loops and calculations then cost one call instead of many.
- **Tags instead of indices.** Agents cannot guess face numbers. Primitives name their faces, operations tag their results, and every operation must carry tags and attributes over to the new geometry.
- **Scripts are transactions.** A script either succeeds or leaves the scene unchanged. Undo and checkpoints use the same copy-on-write snapshots.
- **One API registry.** The Rust definition of a script function also produces its `docs` entry, `Doc/api.md`, parameter checks and error hints.
- **Token budgets are tested.** All MCP tool definitions together stay within 1,500 tokens and a normal `run` reply within 100. Replies list only what changed.
- **The main thread belongs to the preview window,** because macOS requires it. MCP runs on its own thread, and the window is created only on request so that machines without a display work.
- **Sandbox.** Scripts have time and memory limits and reach files only through ClAI's own functions, inside allowed directories.
- **Conventions:** right-handed, Y up, +Z front, metres, `f64` positions in the kernel. `clai-io` converts to and from other conventions.
- **Room for animation.** Node transforms stay separate translation, rotation and scale, and attribute layers are generic enough for joints and weights.
