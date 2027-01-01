-- A modular kit for walls: every part fits into a grid of 3 m, and a plan with letters puts them
-- together. All copies are instances, so changing one part later changes the whole building.
-- Run it with: clai run examples/wall_kit.luau

local cell, h, depth = 3, 3, 0.24
local half = cell / 2

-- Each part of the kit has its position in the middle of its cell, and its outside to the front
local function part(name, line)
  local object = wall(name, line, {h = h, depth = depth})
  -- The foot and the cornice have the same outline everywhere, so that they meet at the seams
  local foot = moulding(name .. "_foot", line, {profile = "skirting", w = 0.06, h = 0.35, offset = depth / 2})
  local cornice = moulding(name .. "_cornice", line, {profile = "cornice", w = 0.16, h = 0.22, offset = depth / 2, at = {0, h - 0.22, 0}})
  return object, foot, cornice
end
local straight = {{-half, 0}, {half, 0}}

local plain, foot, cornice = part("wall", straight)
plain:join({foot, cornice})

local lit, foot, cornice = part("wall_window", straight)
lit:join({foot, cornice})
window("window", {1.3, 1.5}, {wall = lit, at = {0, 0.95, depth / 2}, form = "arch", rise = 0.3, panes = {2, 3}, trim = 0.1})

-- The doorway goes through the foot, so the foot is joined after it is cut
local entry, foot, cornice = part("wall_door", straight)
foot:subtract(box("gap", {1.5, 1, 1}))
entry:join({foot, cornice})
door("door", {1.2, 2.3}, {wall = entry, at = {0, 0, depth / 2}, leaves = 2, trim = 0.15})

local open, foot, cornice = part("wall_arch", straight)
foot:subtract(box("gap", {2, 1, 1}))
open:join({foot, cornice})
open:opening({2, 2.5}, {at = {0, 0, depth / 2}, form = "arch"})

-- The line of a corner runs so that the outside is on its right
local corner, foot, cornice = part("wall_corner", {{half, 0}, {0, 0}, {0, half}})
corner:join({foot, cornice})

local tile = box("floor_tile", {cell, 0.2, cell, anchor = "top"})
tile:faces("top"):inset(0.02):extrude(-0.01)

local kit = {plain, lit, entry, open, corner, tile}
for _, object in kit do
  print(object:name(), object:bounds().size, object:stats().closed)
end
export("wall_kit_parts.glb", kit)

-- The building. Each letter stands for a part and how far it is turned
local parts = {
  r = corner, L = {corner, 90}, J = {corner, 180}, ["7"] = {corner, 270},
  ["="] = plain, D = entry, O = lit,
  ["-"] = {plain, 180}, o = {lit, 180},
  ["("] = {lit, 270}, ["["] = {plain, 270},
  [")"] = {lit, 90}, ["]"] = {plain, 90}, A = {open, 90},
}
layout("house", {
  "r-o-o-7",
  "(     )",
  "[     A",
  "(     )",
  "LO=D=OJ",
}, parts, {cell = cell, keep = true, linked = true, at = {0, 0, -14}})
layout("house_floor", {
  "#######",
  "#######",
  "#######",
  "#######",
  "#######",
}, {["#"] = tile}, {cell = cell, keep = true, linked = true, at = {0, 0, -14}})

-- The parts of the kit in a row in front of it
for i, object in kit do
  object:position({(i - 3.5) * 4, 0, 2})
end
export("wall_kit.glb")
