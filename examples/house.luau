-- A small house with a porch on hilly ground, with a path, a fence, trees and stones.
-- Run it with: clai run examples/house.luau

local w, d = 8, 6
-- Corners of a rectangle around the house, as seen from above
local function around(extra)
  local x, z = w / 2 + extra, d / 2 + extra
  return {{-x, -z}, {x, -z}, {x, z}, {-x, z}}
end

-- The ground is level below the house and along the path
local land = terrain("land", {40, 36}, {h = 4, every = 16, seed = 12})
land:level({{-5, -4}, {5, -4}, {5, 5.5}, {-5, 5.5}}, {y = 0, blend = 4})
local path_line = {{-1.5, 5.4}, {-1, 9}, {1.5, 13}, {1, 18}}
local path = land:level(path_line, {w = 1.6, blend = 1}):tag("path")

-- Walls on a plinth. The plan is the outside of the walls
local base = 0.35
floor("plinth", around(0.08), {h = 0.8, at = {0, base, 0}})
local walls = wall("walls", around(0), {closed = true, line = "outside", at = {0, base, 0}})
wall("partition", {{1, -2.76}, {1, 2.76}}, {depth = 0.12, h = 2.7, at = {0, base, 0}})
door("inner_door", {0.9, 2}, {wall = "partition", at = {1, base, -1}, style = "plain"})

-- Openings are given by their place on the wall, windows with a sill and a casing
door("entry", {1, 2.1}, {wall = walls, at = {-1.5, base, d / 2}, trim = 0.09, open = 25})
local places = {
  {1.6, d / 2}, {3, d / 2},                -- front
  {-2.4, -d / 2}, {0, -d / 2}, {2.4, -d / 2}, -- back
  {-w / 2, 0}, {w / 2, -1.2}, {w / 2, 1.2},   -- sides
}
for i, p in places do
  window("window" .. i, {0.9, 1.2}, {wall = walls, at = {p[1], base + 0.9, p[2]}, panes = {2, 3}, trim = 0.07})
end

-- The roof closes the gables with walls of its own, which get round windows
local eaves = base + 2.7
roof("roof", {w, d}, {pitch = 42, courses = 0.28, h = 0.18, at = {0, eaves, 0}})
for i, side in {1, -1} do
  window("attic" .. i, 0.8, {wall = "roof_gable" .. i, at = {side * w / 2, eaves + 0.8, 0}, form = "circle", panes = 2})
end
local chimney = box("chimney", {0.7, 2.6, 0.7, at = {2.2, eaves + 1.2, -1}, anchor = "bottom"})
chimney:faces("top"):inset(0.14):extrude(-0.3)
moulding("chimney_cap", {{1.85, -1.35}, {2.55, -1.35}, {2.55, -0.65}, {1.85, -0.65}}, {
  closed = true, profile = "steps", w = 0.07, h = 0.16, at = {0, eaves + 3.6, 0},
})

-- The porch in front of the door
local porch = group("porch", {}, {at = {-1.5, base, d / 2 + 0.08}})
floor("porch_floor", {{-1.4, 0}, {1.4, 0}, {1.4, 1.5}, {-1.4, 1.5}}, {h = 0.8, parent = porch})
for i, x in {-1.25, 1.25} do
  column("porch_post" .. i, {h = 2, r = 0.07, square = true, at = {x, 0, 1.35}, parent = porch})
  railing("porch_rail" .. i, {{x, 0, 0.08}, {x, 0, 1.25}}, {h = 0.85, parent = porch})
end
roof("porch_roof", {2.8, 1.5}, {
  kind = "shed", pitch = 10, gable = 0, h = 0.1, overhang = 0.15, courses = 0.25, at = {0, 2, 0.75}, parent = porch,
})
stairs("porch_steps", {h = base, steps = 2, w = 1.4, kind = "solid", at = {-1.5, 0, d / 2 + 1.88}})

-- Points on the ground along a line, at most `step` apart
local function on_ground(points, step)
  local line = {}
  for i = 1, #points - 1 do
    local a, b = points[i], points[i + 1]
    local parts = math.ceil(math.sqrt((b[1] - a[1]) ^ 2 + (b[2] - a[2]) ^ 2) / step)
    for k = if i == 1 then 0 else 1, parts do
      local x, z = a[1] + (b[1] - a[1]) * k / parts, a[2] + (b[2] - a[2]) * k / parts
      table.insert(line, land:raycast({x, 50, z}, {0, -1, 0}).point)
    end
  end
  return line
end

-- Stepping stones, and a fence that follows the ground with a gap for the path
for i, p in on_ground(path_line, 0.85) do
  rock("slab" .. i, {0.8, 0.16, 0.6}, {seed = i, rough = 0.2, at = p - vec(0, 0.08, 0), rot = {0, 40 * i, 0}})
end
local function fence(name, points)
  return railing(name, on_ground(points, 2), {style = "pickets", h = 0.9, r = 0.04, every = 2.5})
end
fence("fence1", {{-2.1, 9}, {-9, 9}, {-9, -6}})
fence("fence2", {{0.3, 9}, {9, 9}, {9, -6}})

-- Trees and stones, away from everything else
local firs = {}
for i, h in {3.2, 2.6} do
  local trunk = cylinder("fir" .. 100 * i, {r = 0.13, h = 1, seg = 10, anchor = "bottom"})
  for k = 0, 2 do
    cone("branches" .. i .. "_" .. k, {
      r = 1.15 - 0.27 * k, h = 0.45 * h, seg = 14, at = {0, 0.7 + 0.27 * h * k, 0}, anchor = "bottom", parent = trunk,
    })
  end
  firs[i] = trunk
end
local free = {"plinth", porch, "porch_steps", "fence1", "fence2", path}
scatter("forest", firs, land, {count = 34, scale = {0.8, 1.5}, avoid = free, seed = 5, linked = true})
local stones = {rock("stone100", {0.7, 0.45, 0.6}, {seed = 2}), rock("stone200", {0.45, 0.3, 0.5}, {seed = 9})}
scatter("stones", stones, land, {
  count = 26, scale = {0.5, 1.3}, tilt = 1, offset = -0.06, avoid = {"forest", table.unpack(free)}, seed = 3, linked = true,
})

print("height", get("chimney_cap"):bounds().max.y, "objects", #find())
export("house.glb")
