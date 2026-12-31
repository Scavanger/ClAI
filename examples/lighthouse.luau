-- A lighthouse on a small island, about 11 m high.
-- Run it with: clai run examples/lighthouse.luau

local base_r, top_r, tower_h = 1.8, 1.1, 8

-- The island: a flat cone with a path of stepping stones
local island = cone("island", {r = 5, r2 = 3.4, h = 0.8, seg = 24, anchor = "top"})
local stones = {}
for i = 1, 5 do
  local z = base_r + 0.1 + i * 0.28
  local stone = prism("stone" .. i, {n = 7, r = 0.16, h = 0.08, at = {0.06 * (-1) ^ i, 0.02, z}})
  table.insert(stones, stone:rotate({0, 25 * i, 0}))
end
group("path", stones)

-- The tower tapers towards the top
local tower = cone("tower", {r = base_r, r2 = top_r, h = tower_h, seg = 32, hseg = 5, anchor = "bottom"})

-- Radius of the tower at a height
local function radius(y)
  return base_r + (top_r - base_r) * y / tower_h
end

-- Door with a frame and a step, facing front
local door = group("door")
box("door_frame", {1.0, 1.9, 0.3, at = {0, 0.95, radius(0.9)}, parent = door}):faces("front"):tag("frame")
box("door_leaf", {0.76, 1.72, 0.06, at = {0, 0.9, radius(0.9) + 0.16}, parent = door})
sphere("door_knob", {r = 0.04, seg = 16, rings = 8, at = {0.28, 0.9, radius(0.9) + 0.22}, parent = door})
box("door_step", {1.3, 0.14, 0.5, at = {0, 0, radius(0) + 0.2}, anchor = "bottom", parent = door})

-- Windows climb around the tower
for i = 1, 4 do
  local y = 1.6 + i * 1.3
  local window = group("window" .. i, {}, {at = {0, y, 0}})
  box("window" .. i .. "_frame", {0.5, 0.8, 0.24, at = {0, 0, radius(y)}, parent = window})
  box("window" .. i .. "_pane", {0.36, 0.66, 0.04, at = {0, 0, radius(y) + 0.13}, parent = window})
  window:rotate({0, i * 90, 0})
end

-- The gallery with a railing, placed on top of the tower
local top = tower:faces("top"):center()
local gallery = group("gallery", {}, {at = top})
cylinder("gallery_floor", {r = 1.75, h = 0.18, seg = 32, anchor = "bottom", parent = gallery})
local posts = 16
for i = 1, posts do
  cylinder("post" .. i, {r = 0.025, h = 0.9, seg = 8, at = {0, 0.18, 1.62}, anchor = "bottom", parent = gallery})
    :rotate({0, i * 360 / posts, 0}, {0, 0, 0})
end
for i, y in {0.55, 1.08} do
  torus("rail" .. i, {r = 1.62, tube = 0.035, seg = 48, tseg = 8, at = {0, y, 0}, parent = gallery})
end

-- The lantern room: a glass prism with the lamp inside and a pointed roof
prism("lantern_sill", {n = 8, r = 1.0, h = 0.3, at = {0, 0.18, 0}, anchor = "bottom", parent = gallery})
prism("lantern_glass", {n = 8, r = 0.9, h = 1.3, at = {0, 0.48, 0}, anchor = "bottom", parent = gallery})
sphere("lamp", {r = 0.35, at = {0, 1.1, 0}, parent = gallery})
cone("roof", {r = 1.2, h = 0.9, seg = 8, at = {0, 1.78, 0}, rot = {0, 22.5, 0}, anchor = "bottom", parent = gallery})
sphere("finial", {r = 0.12, seg = 16, rings = 8, at = {0, 2.7, 0}, parent = gallery})

print("height", gallery:bounds().max.y, "objects", #find())
export("lighthouse.glb")
export("lighthouse.obj")
