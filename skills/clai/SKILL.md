---
name: clai
description: Build, change, inspect, render and export 3D polygon models with ClAI, through its MCP tools (run, view, inspect, docs, session) or the clai command. Use it whenever a 3D object, prop or scene has to be modelled or a GLB, glTF or OBJ file has to be made or edited.
---

# Modelling with ClAI

| Tool | Use |
|---|---|
| `run` | Runs a Luau script. The scene stays between calls. If the script fails, nothing changes. |
| `view` | Renders the scene as one image. `run` returns the same image when it gets `view`. |
| `inspect` | Lists all objects, or measures one of them. |
| `docs` | Explains script functions. |
| `session` | Undo, redo, checkpoints, and `.clai` project files. |

## Workflow

1. **Plan.** Note the real size of the object in metres, its parts, and which parts touch.
2. **Read** `docs` with the query `basics shapes` once. Look up other functions when you need them, several names in one query.
3. **Block out** all large parts in one script and look at them: `run` with `view: {}`.
4. **Refine** one part at a time with small scripts. Set a checkpoint before you try something risky, and use `undo` instead of repairing a wrong step.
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

## Checking

- Look at least once from the front, the side and an angle. The default of `view` shows this in one image.
- The straight views show best whether parts touch. Floating parts are the most common mistake: let parts overlap by a few millimetres.
- Two faces in the same place flicker in other programs. Move one of them by a few millimetres.
- Red stripes are back sides of faces. An open shape that is seen from inside needs `:flip()`.
- Zoom in with `focus`: `"roof"` shows an object, `"crate:panel"` a tagged part. `only: true` hides everything else.
- `mode: "tags"` shows tags as colours, `"wire"` the edges, `"normals"` the directions.
- Compare the size that `inspect` reports with your plan.

An image costs about width x height / 750 tokens, so the default is about 850. For a quick look, `views: ["persp"]` with `size: 400` is enough.

## Limits of this version

There are no functions yet for bevels, extrusion, cutting shapes out of others, UVs or materials. Combine shapes instead, and use `mesh` with your own points and faces for everything else.

## Without MCP

`clai run script.luau` runs a script file in an empty scene, and `clai docs basics` prints the same help. Images are only available through MCP.
