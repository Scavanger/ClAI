---
name: clai
description: Build, change, inspect, render and export 3D polygon models with ClAI, through its MCP tools (run, view, inspect, docs, session) or the clai command. Use it whenever a 3D object, prop or scene has to be modelled or a GLB, glTF or OBJ file has to be made or edited.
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
2. **Read** `docs` without a query once. This reference has the conventions and one line for each main function. Special topics at its end only name their functions: ask for the topic before you use one. Otherwise look up details only when a line leaves something open, several names in one query.
3. **Build** with a few large scripts, not part by part: first all main forms with their cuts and recesses, then all small parts together. Every call sends the whole conversation again, so one script for ten parts is much cheaper than ten scripts. Look at the result of each: `run` with `view: {}`.
4. **Correct** everything you have noticed with one script. Set a checkpoint before you try something risky, and use `undo` instead of repairing a wrong step.
5. **Check** before you call it done, see below.
6. **Export** with `export("name.glb")` in a script, and save the project with `session` if it will be changed later.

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
- Tag faces that will need their own material, for example `:faces("front"):tag("panel")`.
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

Plates, pipes, turned parts and smooth bodies come from outlines, see `docs` with `curves`:

```lua
-- A flat plate with holes, a pipe with round bends, a turned knob and a grip between two outlines
local holes = {circle(0.004, {at = {-0.03, 0}}), circle(0.004, {at = {0.03, 0}})}
shape("flange", rect({0.08, 0.03}, {r = 0.01}), {depth = 0.004, holes = holes})
pipe("tube", {{0, 0, 0}, {0, 0, 0.1}, {0, 0.08, 0.1}}, {r = 0.01, wall = 0.001})
local line = {{0, 0}, {0.01, 0}, {0.006, 0.01}, {0.015, 0.02}, {0, 0.025}}
lathe("knob", fillet(line, 0.003, {closed = false}), {at = {0, 0.075, 0.1}})
loft("grip", {{rect(0.02), at = {0.1, 0, 0}}, {circle(0.006), at = {0.1, 0, 0.08}}})
```

- **Booleans:** pass all cutters in one call, and let them stick out where they shall cut through. They are deleted afterwards unless you set `keep = true`. First `union` what belongs together, then cut the holes: a face with a hole needs edges from the hole to its rim, and short pieces of them limit later bevels. Use `inset` and `extrude` for recesses that follow a whole face, they leave fewer edges.

Symmetric and repeated parts need to be built only once, see `docs` with `modify`:

```lua
-- One half of a tray with a handle, then the other half. The walls get a thickness at the end
local tray = box("tray", {0.2, 0.05, 0.3, at = {0.1, 0.025, 0}})
tray:faces("top"):delete()
tray:faces("right"):inset(0.015):extrude(0.02)
tray:mirror("x")
tray:solidify(0.003)
-- Four feet in a circle, and a mirrored copy as a separate object
cylinder("foot1", {r = 0.01, h = 0.01, at = {0.15, -0.004, 0.1}}):array_around(4, {angle = 360})
box("clip", {0.02, 0.01, 0.04, at = {0.21, 0.05, 0}}):mirror("x", {name = "clip2"})
```

Cushions, handles and other soft bodies come from coarse meshes, see `docs` with `smooth`:

```lua
local soap = box("soap", {0.09, 0.03, 0.06})
-- Edges with a support or a crease stay tight, all others become round
soap:faces("bottom"):outline():crease(0.6)
soap:faces("top"):inset(0.012):extrude(-0.004):outline():support(0.002)
soap:subdivide(3)
```

- **Shading:** edges look smooth up to an angle of 30°. Small round parts with 6 to 10 segments need `:shade(50)`, and `:shade(0)` gives a faceted look.

Let ClAI put things into their place instead of calculating positions, see `docs` with `place`:

```lua
local cabinet = box("sideboard", {1.2, 0.8, 0.4, anchor = "bottom"})
-- From above until it touches, and with its back against a side
cylinder("vase", {r = 0.05, h = 0.25}):place_on(cabinet, {at = {0.4, 0, 0}})
box("sign", {0.3, 0.1, 0.01}):place_on(cabinet:faces("front"), {side = "back"})
box("plinth", {1.1, 0.05, 0.35}):align(cabinet, {x = "center", y = "before", z = "min"})
```

Do not build common details by hand: bolts, gears, threads, handles, cables, vents and panel lines are ready-made, see `docs` with `parts`:

```lua
local unit = box("unit", {0.5, 0.3, 0.3, at = {0, 0.15, 0}})
unit:faces("right"):vent(7, {border = 0.05, depth = 0.01, slanted = true})
unit:cut({-0.1, 0, 0}, {1, 0, 0}):groove(0.004, 0.004)
unit:edges({sharp = 30}):bevel(0.0015)
handle("grip", {w = 0.12, h = 0.035, r = 0.005, foot = 0.01, at = {0.08, 0.05, 0.15}, rot = {90, 0, 0}, parent = unit})
bolt("bolt1", {r = 0.004, head = "socket", at = {0.22, 0.3, 0.12}}):array(2, {0, 0, -0.24})
```

Buildings have functions of their own, see `docs` with `building`. Walls follow a plan of `{x, z}` points, and windows and doors cut their opening themselves:

```lua
local plan = {{-3, -2}, {3, -2}, {3, 2}, {-3, 2}}
floor("ground", plan)
local house = wall("house", plan, {closed = true})
door("entry", {1, 2.1}, {wall = house, at = {-1, 0, 2}, trim = 0.08})
window("window1", {1.2, 1.3}, {wall = house, at = {1.5, 0.9, 2}, panes = {2, 2}})
roof("roof", {6.24, 4.24}, {at = {0, 2.7, 0}, courses = 0.3})
```

For outdoor scenes see `docs` with `landscape`. Make the ground level first, then build, and spread plants and stones last:

```lua
local land = terrain("land", 30, {h = 3})
land:level({{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}, {y = 0})
local hut = box("hut", {6, 3, 4, anchor = "bottom"})
local path = land:level({{0, 3}, {2, 8}, {0, 15}}, {w = 1.5})
scatter("stones", rock("stone1", 0.5), land, {count = 30, tilt = 1, avoid = {hut, path}, linked = true})
```

- **Details on round bodies:** build them flat, place them in front of the body and use `detail:wrap(body)` from the topic `deform`. Then `union` or `subtract` joins or cuts them as usual.
- **Copies:** `array`, `array_around` and `array_along` return a list of objects, which `subtract` takes as cutters. With `join = true` they make one mesh, and pieces that touch are connected. With `linked = true` they make instances: an edit of one changes all of them.
- **Order:** large forms first, then booleans, cuts and insets, bevels at the end. A bevel replaces edges, and every later step has more faces to deal with.
- **Bevel almost everything.** Real objects have no perfectly sharp edges, and without bevels they catch no light. Use about 1 to 2 % of the size of the part. One segment is enough for small props, 4 look round.
- **All edges of a corner in one call,** for example `edges({sharp = 30}):bevel(0.01)`. Bevelling them one after the other makes untidy corners.
- **Read the warnings.** If a bevel was narrower than wanted, there was no space: bevel earlier, or select fewer edges.
- **Bends need edges across.** Create the shape with `seg` or `hseg`, or add edges with `loop_cut`, before `bend`, `twist` or a `move` with `falloff`.
- **Tag what you select twice.** Results of `inset` and `extrude` can be tagged directly and found again after later edits.
- Selections move in scene coordinates, objects relative to their parent.

## Checking

- Look at least once from the front, the side and an angle. The default of `view` shows this in one image.
- Floating parts are the most common mistake: use `place_on`, or let parts overlap by a few millimetres. `inspect` names parts that just miss another one.
- `inspect` and `export` name faults of the meshes, such as holes, faces that look inwards, or faces that flicker because they are in the same place, and say what helps. No line means that there are none. `repair()` removes those with only one sensible solution, see `docs` with `check`:

```lua
-- An imported or damaged mesh: first repair it, then look at what is left
local crate = box("damaged", 1)
crate:faces("top"):split()
crate:flip()
print(crate:repair())
for _, found in lint(crate) do print(found.text) end
```

- Say at the end of a script what the model has to be like, with `expect`. It costs nothing if everything is right, and otherwise a warning names the difference. It also compares the size with your plan and the number of triangles with a budget:

```lua
box("seat", {0.4, 0.04, 0.4, at = {0, 0.43, 0}})
for i, x in {-0.15, 0.15} do
  box("leg" .. i, {0.04, 0.42, 0.3, at = {x, 0, 0}, anchor = "bottom"})
end
expect({size = {0.4, 0.45, 0.4}, tris = 200, connected = true, clean = true})
```

- If there is an image of the real object on a plain background, give its path to `view` as `reference`, with the direction it was taken from in `views`. Position and size do not matter. The reply says how well the outline matches, and the image shows what is missing or too much. First correct `width/height`, then the largest area that differs. Scripts get the same score from `compare`, and can search for a value with it:

```lua
local best = {score = 0}
for r = 0.04, 0.08, 0.005 do
  lathe("try", {{0, 0}, {r, 0}, {0.03, 0.15}, {0, 0.15}})
  local score, text = compare("photo.png", "try", {view = "front"})
  if score > best.score then best = {score = score, r = r, text = text} end
  get("try"):delete()
end
print(best)
```

- `before: 1` shows the scene of one step ago next to the current one, and the name of a checkpoint works as well. Use it to see whether a change is an improvement.
- Red stripes are back sides of faces. An open shape that is seen from inside needs `:flip()`.
- Zoom in with `focus`: `"roof"` shows an object, `"crate:panel"` a tagged part. `only: true` hides everything else.
- `mode: "tags"` shows tags as colours, `"wire"` the edges, `"normals"` the directions.
- `section: "x"` cuts the model open in the middle, `"x=0.2"` at a position. Use it for hollow things, drilled holes, threads, and to see how deep parts reach into each other.

The preview window is for the user, you cannot see it. Open it with `session` and `preview_on` when they want to watch or look at the model themselves. It follows every change, and they may close it at any time. They can look at an exported file with `clai view model.glb`, which also works without you.

An image costs about width x height / 750 tokens, so the default is about 850. For a quick look, `views: ["persp"]` with `size: 400` is enough.

## For game engines

When the model is finished, `export_game` writes it with simpler versions for a distance and with convex hulls for collisions. It makes them from the current state, so nothing has to be kept up to date, and the scene stays as it is. See `docs` with `game`:

```lua
local lamp = lathe("lamp", {{0, 0}, {0.1, 0}, {0.1, 0.02}, {0.02, 0.04}, {0.02, 1.5}, {0.12, 1.6}, {0, 1.7}})
print(export_game("lamp.glb", lamp, {lods = {0.5, 0.2}, hulls = 4, engine = "godot"}))
```

- Everything in the list of objects gets its own levels, together with what is below it. Put the parts of one prop below one object.
- `reduce` lowers the number of triangles of the model itself. First try it with a `duplicate`, and look at both.

## Limits of this version

There are no functions yet for UVs or materials. Use `mesh` with your own points and faces for shapes that nothing else can make.

## Without MCP

`clai run script.luau` runs a script file in an empty scene, and `clai docs` prints the same reference. Images are only available through MCP.
