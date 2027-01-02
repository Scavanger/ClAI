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
- **Token budgets are tested.** All MCP tool definitions together stay within 1,500 tokens, a normal `run` reply within 100 the reference from `docs` within 4,000 and the skill within 3,000. Replies list only what changed.
- **The main thread belongs to the preview window,** because macOS requires it. MCP runs on its own thread, and the window is created only on request so that machines without a display work.
- **Sandbox.** Scripts have time and memory limits and reach files only through ClAI's own functions, inside allowed directories.
- **Conventions:** right-handed, Y up, +Z front, metres, `f64` positions in the kernel. The origin of texture coordinates is at the bottom left. `clai-io` converts to and from other conventions.
- **Room for animation.** Node transforms stay separate translation, rotation and scale, and attribute layers are generic enough for joints and weights.

## Mesh kernel

`clai-mesh` stores a half-edge mesh with faces of any size.

- Half-edges are stored in pairs, so edge `i` owns the half-edges `2i` and `2i + 1`. A half-edge with a face is also that face's corner at the vertex where it starts; corner attributes are indexed by half-edge.
- At most two faces meet at an edge, and all faces around a vertex can be reached from each other by walking around it. A vertex may lie on several borders, but two closed surfaces never share one. `Mesh::from_polygons` cuts other input open and reports it.
- Removed elements leave gaps, so indices stay valid while a script runs. `Mesh::compact` closes the gaps afterwards.
- Every element stores one number for all its tags: the index of a tag combination in a table of the mesh. Operations carry tags over by copying it.
- A face can refer to the exact round surface it stands for (`CurvedSurface`): a cylinder, cone, sphere or torus of a standard size and a transform from there into the mesh, which covers uneven scale as well. Basic shapes set it. Flat faces have no entry, because their plane follows from their corners. `Mesh::surface` returns both.
- A `Selection` remembers for which layout of the mesh it was made, so using it after a rebuild is an error instead of a wrong result.
- `Mesh::validate` checks the structure. Tests call it after every operation.

### Operations

Operations live in `src/edit/` and follow common rules:

- They are atomic: `Mesh::atomic` restores the mesh if an operation fails. Reasons for a refusal are written for agents, because they end up in the message of the script.
- Elements that still exist keep their index. A selection made before an operation can be used after it.
- Parts of a face keep its tags. New surfaces only get a tag that says what they are (`wall`, `rim`, `fill`, `bridge`, `bevel`, `cut`), because they do not belong to the front or top any more. A rim also keeps the tags of its face, and a bevel gets those of its edge. Joined faces keep the tags they have in common.
- Parts of a face keep its round surface, new surfaces have none. After an operation, `Mesh::check_surfaces` compares all faces that have changed with their old distance from the surface and removes the entry where it is not true any more.
- Scripts use scene coordinates. `Mesh::edit_in` moves the mesh there and back, and points that were not touched keep their exact values.
- There are two ways to change the structure. Local changes such as extrusions and cuts edit the half-edges directly. Everything that joins or replaces faces in a wider area describes the new list of faces as a `Draft`, which builds the mesh again and hands over indices, tags and attributes.
- A bevel is planned for a width of one. All new points move in proportion to the width, so the largest width that fits follows from the edges that shrink.
- Booleans (`boolean.rs`) use Manifold for the shape only. All objects are put into one mesh, and every triangle that goes to Manifold has the number of its flat section, which comes back with the result. Points on straight lines are removed, the triangles of a section are joined to as few faces as possible, and a `Draft` connects them with the old faces, corners and edges. Attributes of new corners are calculated from the place in the old face.
- Coordinates of the other objects that almost match those of the first one are moved exactly there before a boolean. Otherwise, rounding in a script would leave thin gaps between faces that should touch.
- Mirroring and joined arrays both use `Mesh::repeat`. It joins vertices of different copies only, removes faces that lie on each other between two copies, and leaves the rest to `from_polygons`, which keeps solids apart that only touch. A mirror cuts away everything behind its plane first. A copy of a round face refers to the same surface if the surface did not change, as in both halves of a cylinder.
- `Curve` is the path for everything that follows a line. Things on it stay upright. Only where it is so steep that this would turn them around suddenly, each direction follows from the one before.
- Shapes from outlines (`outline.rs` for the lines, `sweep.rs` for the bodies) all connect copies of a line from section to section, whether it moves along a path, around an axis or changes its form. They are finished meshes like the basic shapes and not operations. Lines that cross themselves, and bends that are too tight for a profile, are refused, because the faces would run through each other.
- In sharp corners of a path, a section is stretched so that the profile keeps its size before and after it. Round bends use the exact directions of their arcs instead.
- Smooth subdivision (`subdivide.rs`) follows Catmull and Clark. An edge with a crease stays sharp for some steps and then becomes round, as in OpenSubdiv, and the crease is stored as an edge layer. A face whose middle does not see all of its corners is divided into quads first.
- Support edges (`support.rs`) are not bevels. They divide the faces next to an edge without moving anything, so that they also work at corners that point inwards.
- `wrap.rs` lays a flat mesh onto another one. Each vertex goes straight ahead on the surface from triangle to triangle, first along the longer side of the flat mesh and then across, so that lengths stay the same. The ways follow the smooth normals, because on the bare triangles two ways would part behind a vertex that lies between them. Before that, the flat mesh is cut where the surface bends by more than 10 degrees.
- `Ground` (`ground.rs`) has the triangles of any number of meshes as seen from above, sorted into a flat grid. It answers how high the surface is at a place and how far something has to fall until it touches it, which also finds the place where two edges cross. `Mesh::level` (`level.rs`) makes the ground flat below an area or along a road.
- Normals are weighted by angle and area, so that large faces look flat next to a narrow bevel. All connected faces in the same plane count as one for this.
- Whether an edge looks hard depends on the angle between its faces. Faces carry the limit and edges a fixed look, if a script has set them, so that both survive every operation and the project file. `Mesh::looks_hard` is the one place that decides, for exported normals and for the lines in images. `Mesh::is_sharp` only measures the angle.
- `reduce.rs` lowers the number of triangles. meshoptimizer decides which vertices disappear, first those that nobody sees and then those that change the shape and its shading least. Everything else happens around it: borders of tags that were given on purpose and of texture coordinates stay, new triangles find back to the closest old face for their tags, flat areas become single faces again, and edges of round sides keep looking smooth. Connected parts that the library would tear open are reduced less. `Reducer` looks for one common error for several meshes, so that small ones lose more.
- `tests/chains.rs` runs random chains of all operations and checks structure and tags after each step. A new operation belongs into its list.

### Analysis

- `Mesh::lint` (`lint.rs`) must not report anything about a sound mesh, because agents pay for every line. Each fault therefore has a limit below which nobody sees it, measured against the size of the mesh. What is only sometimes a fault, such as a round side with few faces, is only reported on request. A test runs all examples and expects no findings.
- `shells.rs` decides which side of a surface is the outside. Borders that lie on each other connect parts to a group, in which all faces have to look to the same side. A group whose faces look to all sides is a body, and the sign of its volume says whether it is inside out. Open borders of a body are holes, those of a sheet are not. A closed group that looks inwards within another one is a cavity.
- `Mesh::repair` (`edit/repair.rs`) uses the same functions, and only removes faults with one sensible solution. Holes stay, because they may be wanted.
- `Tree` (`tree.rs`) finds triangles that are close to each other, within one mesh or between two.
- `Bodies` (`contacts.rs`) connects all pieces that touch each other. What neither reaches the lowest point nor stands on a height of zero floats. Gaps that nobody sees count as contact. `Volumes` measures how deep meshes reach into each other with a boolean, but only for pairs whose surfaces cross or that contain each other.
- `Hulls` (`hulls.rs`) surrounds shapes with convex hulls for collisions. Manifold cuts the piece with the most empty space in its hull with a plane, always the one of some candidates that removes most of it, and afterwards hulls are joined where this adds the least volume. Bolts and other details that hardly stand out get no hull.
- `inspect` and `export` add faults and parts that just miss another one to their replies. Larger gaps are usually wanted, so only `floating` and `expect` name them. `expect` warns and does not fail, because otherwise the work of the whole script would be lost.

## Texture coordinates

They are a corner layer (`uv0`) that exists only after something was unwrapped or projected. All operations keep it (`uv.rs` in the kernel): parts of a face keep their place, and new faces continue the one of a neighbour. An edge where its two sides do not meet in the image is a seam, which follows from the coordinates. What a script wants for the next unwrapping (`cut` or `join`) is a separate edge layer.

`clai-uv` lays the finished shape flat. Shapes do not come with coordinates of their own, because edits would leave little of them, while the finished mesh still knows its round surfaces.

- `seams.rs` divides the surface. Smooth areas belong together, flat ones stay whole, and round sides become one part even if other bodies cut into them. Then parts are joined again as long as the result is still nearly exact: bevels and narrow sides go to the face they surround, and the sides of long bodies with round edges become one unrolled belt.
- `flatten.rs` lays each part flat with the first method that fits: flat faces as they are, cylinders and cones unrolled from their exact surface, strips of quads as straight grids (`grid.rs`), and everything else with least squares conformal maps that are relaxed afterwards (`relax.rs`). The result is checked for upside down faces, for faces above each other and for distortion. `islands.rs` divides a part that fails at the place where it failed, and asks xatlas (`atlas.rs`) only if a single smooth part cannot be solved.
- Rough ground would fall into thousands of pieces, because it has hard edges everywhere. `surface.rs` finds the parts that are seen from one side as a whole and end at sharp edges. They lie flat like a map, even if steep places are stretched then.
- Seams go to the back or the bottom where a part has to be cut open.
- Strips that are much longer than the whole image should be, such as pipes and mouldings, are cut across. Otherwise, one of them would decide the scale of all islands.
- `pack.rs` turns islands upright if they have a direction. With a `size`, islands are not packed: they keep their real scale and the place they have in the scene, so that a texture continues from one object to the next.
- `place.rs` puts islands into an image and looks for the largest scale at which all of them fit. Boxes around them are stacked exactly. If the islands leave much of their boxes empty, as frames and discs do, their real shape is also tried on a grid of 512 x 512 cells, where small islands get into the holes of large ones. The better result counts.
- `images.rs` does the same for several meshes that share an image. All of them come in scene coordinates, so that every metre gets the same number of pixels. With a given density, the image becomes as large as it has to be.
- `stack.rs` finds islands with the same form by turning one of them until all corners lie on those of the other. Only the first one gets a place, and the others follow it. Mirrored islands are turned around again when they are packed without stacking.
- `Stats` measures the result for `inspect`, the tests and the images. The stretch tells how much longer or shorter lengths in the image are than the average, for all but the worst twentieth of the area. A stretch of 1 is exact.
- The tests draw all islands into an image to prove that nothing overlaps.

## Scene

`clai-scene` holds named nodes with a transform, an optional parent and an optional mesh.

- Cloning a scene is cheap because meshes are shared until one of the clones edits them. Transactions, undo and copies of objects all rely on this.
- Instances share their mesh for good. They have the same number in `Node::link`, and `Scene::mesh_mut` returns a guard that gives the edited mesh to all of them. Ordinary copies also share the mesh, but only until one of them is edited.
- Node ids are never reused, so a script that keeps an object it has deleted gets an error instead of another object.
- A node cannot be skewed, because translation, rotation and scale cannot express that. Operations that would need it return an error.
- `History` keeps earlier scenes for undo and named checkpoints. It forgets the oldest steps after 100 steps or when their meshes need more than 1 GB. `new`, `open` and `restore` are steps too, so none of them can lose work.

## Scripts

`clai-script` runs each script in a new Luau state with a copy of the scene and replaces the scene only if the script succeeds.

- Every function is one `Func` entry in `src/api/`: parameters with types and defaults, description, example and the Rust code. The registry checks arguments before the code runs, and `docs.rs` turns the same entries into help texts and `Doc/api.md`. Tests run every example.
- `docs` without a query returns the reference: the basics and one line for each main function. It shows only the first sentence of a description, so that one has to say what matters most, such as the tags of a shape.
- Agents carry the reference through the whole conversation, and a test limits it to 4,000 tokens. Functions that only some models need therefore belong to a topic with `is_special`. The reference has one line for such a topic, which names its functions, and `docs` with the name of the topic explains them. Where the examples of the functions do not show how they work together, the topic has an example of its own. Names alone must be enough to find a function, and errors about a wrong call of a special function end with its signature, because agents may call it without having read more.
- Levels of detail and collision hulls (`src/api/game.rs`) exist only in the exported file. In the scene they would be outdated after the next edit, and every image, count and check would have to leave them out.
- Functions return a `Ret` value and never touch Luau themselves.
- Ready-made parts such as bolts and gears are Luau scripts in `src/generators/` that use the same functions as agents do. Their entries in `src/api/parts.rs` have parameters and documentation like all others, so the script gets a table of checked arguments. It builds the part at the origin, and the host puts the result in its place, unless the script did that itself and set `o.placed`, as windows in a wall do. Parts of buildings work in the same way, their entries are in `src/api/building.rs`, as do terrain and rocks in `src/api/landscape.rs`. A part that fails leaves nothing behind, and the error names the line of the agent's script. `docs` with `gear.luau` shows the source.
- Everything random takes a seed and gives the same result on every computer, apart from rounding: Rust code uses `random.rs`, and generators use `math.noise` or count on from the seed themselves, never `math.random`.
- Error messages start with script name and line, say what was expected and suggest the probable name. They are the main help for agents, so tests compare them word by word.
- The time limit also covers `pcall` loops: once it is reached, every further step of the script fails.

## MCP server

`clai mcp` serves one agent over standard input and output. Nothing else may be written to the standard output.

- `tools.rs` has the definitions of the five tools, `session.rs` the state behind them and `server.rs` the connection. Agents pay for the definitions in every conversation, so explanations of script functions belong into the `docs` tool.
- Calls run one after the other in the order in which they arrive, because agents send several at once and expect that a view shows the result of the script before it.
- Problems an agent can solve are tool results with `isError`, because clients hide protocol errors from the agent.
- Replies name only what changed. Objects whose names differ only in their numbers share a line (`+ bolt1 .. bolt40 (40x) 32v 18f, closed`), as do objects in `inspect`.
- Only calls that change the scene are undo steps. `save` refuses to replace a project that was not opened or saved in the same session, unless the agent asks for it.
- `skills/clai/SKILL.md` tells agents how to proceed and is part of the program (`clai skill`). It explains no single functions, because `docs` does, and what only some models need belongs into the special topics, because the skill is a part of every conversation. Tests run the scripts in it.
- The working directory limits which files an agent can reach. Some clients start servers in the root of the file system, so the server refuses to start there without `--dir`.
- `crates/clai/tests/mcp.rs` starts the finished program like a client and checks replies, images, errors and token budgets.

## Images

`clai-render` draws a scene into an image in main memory, without a window.

- One image shows one or more views. The six sides have no perspective and share one scale, so sizes can be compared. All other angles have perspective.
- The camera moves as close as the content allows, and the shape of the image follows the shape of the content. Empty space in an image costs tokens but shows nothing.
- Back sides of faces have red stripes in every mode, which makes flipped faces visible.
- In the tag mode, a face has the colour of its rarest tag, because that one says most about it. Edges with tags are drawn as thick lines.
- The squares of the checker mode have almost the same size on all objects, because they are measured in the scene, and the colour of their island. What has no texture coordinates is pink.
- The mode `uv` draws textures as flat sheets (`sheets.rs`), which is a model of its own in front of the same cameras. Objects that share a mesh have one sheet.
- A section cuts a copy of each mesh with `plane_cut`, closes it and draws the half behind the plane. The half towards the camera of the first view that does not look along the plane is left out. Open surfaces stay open there, so a wall without thickness shows as a line.
- `render_change` draws two states of a scene with the same cameras and colours. An object that exists in only one of them is no error.
- `reference.rs` finds the object in a photo or drawing: everything that is not transparent, or not connected to the border through a colour that changes only slowly. Soft shadows then belong to the background. If that does not work, the agent gets an error, because a wrong outline would mislead it.
- The outline of the model is calculated on the CPU, always in the same size, and then moved and scaled until it covers the reference best. The score is the common area divided by the whole area of both. It therefore needs no graphics adapter, and scripts can call `compare` many times.
- Names of views, axes, scale and legend are drawn into the finished image on the CPU.
- Coordinates are relative to the centre of the content before they become `f32`, so that models far away from the origin do not jitter.
- Without a graphics card, wgpu uses a software adapter. Errors of the adapter come back as errors and never as a panic, because the MCP server has to survive them.
- Tests compare images with `crates/clai-render/tests/images`. Adapters differ slightly, so a small share of the pixels may be different. CI runs them on all three platforms and keeps the images of failed comparisons as artifacts. After a wanted change, run `UPDATE_IMAGES=1 cargo test -p clai-render` and look at the new images.

## Preview window

`clai-render::preview` shows the same model in a window for the user. It uses the pipelines, shader and model of the images (`painter.rs`, `model.rs`), but opens its own graphics device, so that a problem of the window does not affect the images.

- `preview::run` keeps the main thread for the window and does all other work on a second thread, which controls the window through a `Preview`. The event loop starts with the first request to open the window. It can be created only once in a program, so it keeps running after the window was closed.
- Every message contains a whole scene. That is cheap, because scenes share their meshes. The window compares it with the one before and builds the model only if something has changed.
- The window draws only after input or changes. While nothing happens it needs no computing time.
- The camera keeps the whole model in view until the user pans or zooms. After that it stays where the user has put it, whatever the agent does.
- An error of the window closes it and is written to the error output. Nothing else depends on the window.
- `clai view` looks at the time and size of its files five times per second instead of asking the system for changes, which works the same everywhere, also on network drives. It loads them only after they have stayed the same for one interval, so it rarely meets a half-written file. If it does, the last model stays visible below the message.
- Model and sheets have a camera each, so that the user finds both as they were. Sheets cannot be turned.
- Hidden and selected objects are remembered by name, so they stay the same when the scene is replaced by a similar one. They belong to the window and never change the scene.
- The window is dark, the images are light. `theme.rs` has the colours that differ. The colours of the model and its tags are the same in both.
- `icon.png` is drawn from `icon.svg`. Windows shows it in the title bar and the taskbar, X11 in the way the desktop wants it. Wayland and macOS have no icons for single windows.
- `viewer.rs` handles input and controls, `objects.rs` prepares the list and the numbers, and `screen.rs` draws into any image. None of them knows the window, so tests run them without a display and send them events. `window.rs` connects them with winit.

## Files

`clai-io` turns objects into bytes and back. It does not open files itself, apart from `FileAccess`, which decides whether a script may use a path.

- Exports are collected while the script runs and written after it has succeeded.
- Importers fill a `Surface` with polygons and corner data, which builds the mesh, reports repairs and drops normals that ClAI would calculate anyway.
- `Space` has the axes and the unit of a file. Exporters get a scene that is already in the coordinates of the file, and what importers add to the scene is changed back afterwards, so neither of them has to know about it. No extra node is needed for this, because right angles can be moved into all transforms and meshes without loss.
- `layout.rs` decides which coordinates a file gets: those that are usual for the format, or those of the program that will read it. [File formats](formats.md) lists them. In files for Unreal the model looks along X, but an FBX file must not say so, because Unreal would turn it back to where it expects the front of other files.
- A `Tree` adds the nodes of formats with a hierarchy. If a transform is skewed, which the three parts of ours cannot express, the meshes below it make up for the difference.
- Formats that have materials get the tags that start with `mat.`, and importers turn names of materials into such tags. glTF needs a separate list of triangles for each material, which the importer joins again.
- `losses.rs` compares what the objects have with what the format stores, and `export` passes it on as a warning. A test writes a scene that has everything in every format, reads it again, and expects exactly the differences as warnings.
- FBX has no public description. `fbx/binary.rs` writes the container and `fbx/export.rs` the smallest content that Maya, Blender and ufbx accept, always with the same date, so that equal scenes give equal files. ufbx reads the format. Blender stores its metres as a scale of 100 in each object, which the importer moves into the meshes.
- USD is read and written with the crates `openusd` and `openusd-schemas`. They know how files are put together from others, with references, variants and instances, so the importer only sees the result. Other files are read through `usd/files.rs`: it notes what is missing, `FileAccess` decides, and the file is opened again. A mesh that several objects share is stored once, and the others refer to it. Meshes of objects that have children are stored next to those children under a name with `Shape`, because USD does not want objects inside of meshes. The importer joins them again, also for files from Blender and Maya.
- DAE is written for older programs as COLLADA 1.4. Its reader loads the whole file as a tree of `xml::Element`, because its parts refer to each other.
- OBJ keeps polygons and writes face tags as groups. Maya and Unreal make an object of each group, so files for a program have one group per object. glTF keeps the hierarchy and stores a mesh that several objects share only once. Which of them are instances is known only to project files. Its importer joins points at the same place, because glTF stores a point once per normal.
- Files can contain anything. Importers check every index, and a property test feeds them damaged files.

A project (`.clai`) keeps a scene without loss. It is a ZIP archive:

- `scene.json` has the format version, the nodes with parent, transform and mesh, and for each mesh the element counts, tags, attribute layers and round surfaces.
- `meshes/<n>.bin` has the numbers of one mesh, little-endian and without gaps: points (`f64`), corners per face, point of each corner, tag combination of each vertex, edge and face, then the layers.
- Meshes are stored as polygons and not as half-edges, see `Parts` in `clai-mesh`. The format therefore does not depend on the kernel. Edges have no entry of their own; they are numbered in the order in which the corners reach them.
- Change `VERSION` in `project.rs` when older versions of ClAI would misread a new file. New optional fields do not need it.
