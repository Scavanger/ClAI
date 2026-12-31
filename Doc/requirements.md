# Requirements

What ClAI is meant to do. For how it is built, see [architecture.md](architecture.md).

## Background

AI agents have become good at creating 3D models, especially together with software such as Blender. Blender brings overhead, though: a user interface nobody looks at, and MCP bridges that mostly run through Python and use more tokens than necessary. ClAI is a lean, fast and token-efficient alternative with which agents create and texture mesh-based 3D objects. The name plays on *clay* and *AI*.

## Requirements

- **Platforms:** Windows, Linux and macOS.
- **Language:** Rust. Proven C and C++ libraries are allowed if they are linked statically.
- **Interface:** no graphical interface, except for a preview window the user can switch on to check the results.
- **Geometry:** polygon meshes for games, renders and video. NURBS and CAD features are out of scope.
- **Core functions:** modelling, UV unwrapping and texturing.
- **Asset focus:** hard-surface objects and props, architecture and environments. Organic models, characters and low-poly tools may follow later.
- **Textures:** procedural PBR materials, baked maps, and image files that are imported and projected. ClAI does not call external services.
- **Import and export:** glTF/GLB, OBJ, STL, PLY, FBX, USD, 3MF and DAE.
- **Made for agents:** built-in functions help agents to select, place, check and judge their work, so that models, UVs and textures turn out better.
- **MCP:** a built-in interface that keeps tool definitions and replies small.
- **Skill:** a skill in this repository teaches agents to use ClAI efficiently.
- **Animation:** not part of the current work, but the design must leave room for it.

## Order of work

Modelling comes first, then UV unwrapping, then texturing. Each step includes tests and documentation and ends with a version that can be run and tried out.
