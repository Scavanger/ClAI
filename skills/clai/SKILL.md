---
name: clai
description: Build, change, inspect, render and export 3D polygon models with ClAI, through its MCP tools (run, view, inspect, docs, session) or the clai command. Use it whenever a 3D object, prop or scene has to be modelled or a file such as GLB, FBX, USD, OBJ or STL has to be made, edited or converted.
---

# Modelling with ClAI

| Tool | Use |
|---|---|
| `run` | Runs a Luau script. The scene stays between calls. If the script fails, nothing changes. |
| `view` | Renders the scene as one image. `run` returns the same image when it gets `view`. |
| `inspect` | Lists all objects, or measures one of them. Lines with `!` are faults. |
| `docs` | Short reference that names all script functions, or details of some. |
| `session` | Undo, redo, checkpoints, `.clai` project files, and the preview window. |

## Workflow

1. **Plan.** Note the real size of the object in metres, its parts, and which parts touch.
2. **Read** `docs` without a query once. This reference has the conventions and one line for each main function. Look up details only when a line leaves something open, several names in one query.
3. **Build** with a few large scripts, not part by part: first all main forms with their cuts and recesses, then all small parts together. Every call sends the whole conversation again, so one script for ten parts is much cheaper than ten scripts. Look at the result of each: `run` with `view: {}`.
4. **Correct** everything you have noticed with one script. Set a checkpoint before you try something risky, and use `undo` instead of repairing a wrong step.
5. **Check** before you call it done, see below.
6. **Export** with `export("name.glb")` in a script, or for a game engine with `export_game` from the topic `game`, and save the project with `session` if it will be changed later. For a certain program, `export("name.fbx", object, {app = "unreal"})` sets the axes and the unit.

## Scripts

```lua
local top_h, height, inset = 0.04, 0.74, 0.08
local size = vec(1.4, 0, 0.7)
local desk = group("desk")
box("top", {size.x, top_h, size.z, at = {0, height, 0}, anchor = "top", parent = desk})
for i, corner in {vec(-1, 0, 1), vec(1, 0, 1), vec(-1, 0, -1), vec(1, 0, -1)} do
  local at = {corner.x * (size.x / 2 - inset), 0, corner.z * (size.z / 2 - inset)}
  -- 5 mm longer than the gap, so that leg and top overlap
  cylinder("leg" .. i, {r = 0.025, h = height - top_h + 0.005, seg = 16, at = at, anchor = "bottom", parent = desk})
end
```

- Calculate positions from variables. When one size changes, everything else follows.
- Put parts that belong together below a `group`. Positions are then relative to the group, and the whole part can be moved, turned, duplicated or deleted.
- Number equal parts (`leg1`, `leg2`). Replies then combine them in one line, and `find("leg*")` returns all.
- To change a part, get it with `get("top")`. To rebuild one, delete its group and create it again. Do not run the whole script again, because the names are already taken.
- Tag faces by their material, for example `:faces("front"):tag("mat.wood")`, which becomes a material in files.
- Use 8 to 16 segments for small round parts and 24 to 48 for large ones.

## Editing shapes

Start with the basic shape that is closest, then change parts of it. One mesh with details looks better than many boxes that touch.

```lua
local cabinet = box("cabinet", {0.8, 0.9, 0.45, at = {0, 0.45, 0}})
-- A line across the front divides it into a drawer and a door
cabinet:faces("front"):cut({0, 0.68, 0}, {0, 1, 0})
local parts = cabinet:faces("front"):inset(0.04, {each = true}):extrude(-0.015, {each = true})
parts:inset(0.03, {each = true}):extrude(0.01, {each = true}):tag("panel")
-- Edges between two sides are selected by the tags of both
local top = cabinet:faces("top"):extrude(0.03)
cabinet:faces("wall", {y = {0.89, 0.94}}):extrude(0.02)
top:tag("worktop")
cabinet:edges({sharp = 30}):bevel(0.003, {seg = 2})
```

Holes, slots and shapes that grow into each other are made with closed objects:

```lua
local plate = box("plate", {0.2, 0.02, 0.1})
plate:union(cylinder("boss", {r = 0.02, h = 0.03, at = {0, 0.02, 0}}))
local drills = {}
for i, x in {-0.08, 0, 0.08} do
  drills[i] = cylinder("drill" .. i, {r = 0.006, h = 0.2, at = {x, 0, 0}})
end
plate:subtract(drills):tag("hole")
plate:edges({sharp = 30}):bevel(0.001, {seg = 2})
```

- **Booleans:** pass all cutters in one call, and let them stick out where they shall cut through. They are deleted afterwards unless you set `keep = true`. First `union` what belongs together, then cut the holes: a face with a hole needs edges from the hole to its rim, and short pieces of them limit later bevels. Use `inset` and `extrude` for recesses that follow a whole face, they leave fewer edges.
- **Shading:** edges look smooth up to an angle of 30°. Small round parts with 6 to 10 segments need `:shade(50)`, and `:shade(0)` gives a faceted look.
- **Order:** large forms first, then booleans, cuts and insets, bevels at the end. A bevel replaces edges, and every later step has more faces to deal with.
- **Bevel almost everything.** Real objects have no perfectly sharp edges, and without bevels they catch no light. Use about 1 to 2 % of the size of the part. One segment is enough for small props, 4 look round.
- **All edges of a corner in one call,** for example `edges({sharp = 30}):bevel(0.01)`. Bevelling them one after the other makes untidy corners.
- **Read the warnings.** If a bevel was narrower than wanted, there was no space: bevel earlier, or select fewer edges.
- **Tag what you select twice.** Results of `inset` and `extrude` can be tagged directly and found again after later edits.
- Selections move in scene coordinates, objects relative to their parent.

## Special topics

The reference lists them at its end and only names their functions. Ask `docs` for a topic before you use it, for example `docs` with `curves`: it explains the functions and shows how they work together. Do not build by hand what one of them offers:

- plates with holes, pipes, turned parts and bodies between outlines (`curves`), cushions and other soft bodies (`smooth`)
- bolts, gears, handles, cables, vents and panel lines (`parts`), details on round bodies (`deform`)
- symmetric halves, copies in rows and circles, walls with a thickness (`modify`), parts that stand on others (`place`)
- houses (`building`), outdoor scenes (`landscape`), and files for game engines (`game`)

## Checking

- Look at least once from the front, the side and an angle. The default of `view` shows this in one image.
- Floating parts are the most common mistake: use `place_on`, or let parts overlap by a few millimetres. `inspect` names parts that just miss another one.
- `inspect` and `export` name faults of the meshes, such as holes, faces that look inwards, or faces that flicker because they are in the same place, and say what helps. No line means that there are none. `repair()` removes those with only one sensible solution.
- Say at the end of a script what the model has to be like, for example `expect({size = {0.4, 0.45, 0.4}, tris = 500, connected = true, clean = true})`. It costs nothing if everything is right, and otherwise a warning names the difference. `connected` finds floating parts, `clean` faults.
- If there is an image of the real object on a plain background, give its path to `view` as `reference`, with the direction it was taken from in `views`. Position and size do not matter. The reply says how well the outline matches, and the image shows what is missing or too much. First correct `width/height`, then the largest area that differs.
- `before: 1` shows the scene of one step ago next to the current one, and the name of a checkpoint works as well. Use it to see whether a change is an improvement.
- Red stripes are back sides of faces. An open shape that is seen from inside needs `:flip()`.
- Zoom in with `focus`: `"roof"` shows an object, `"crate:panel"` a tagged part. `only: true` hides everything else.
- `mode: "tags"` shows tags as colours, `"wire"` the edges, `"normals"` the directions.
- `section: "x"` cuts the model open in the middle, `"x=0.2"` at a position. Use it for hollow things, drilled holes, threads, and to see how deep parts reach into each other.

The preview window is for the user, you cannot see it. Open it with `session` and `preview_on` when they want to watch or look at the model themselves. It follows every change, and they may close it at any time. `clai view model.glb` shows them an exported file without you.

An image costs about width x height / 750 tokens, by default about 850. For a quick look, `views: ["persp"]` with `size: 400` is enough.

## Limits of this version

There are no functions yet for UVs, and materials have only names. Use `mesh` with your own points and faces for shapes that nothing else can make.

## Without MCP

`clai run script.luau` runs a script file in an empty scene, and `clai docs` prints the same reference. Images are only available through MCP.
