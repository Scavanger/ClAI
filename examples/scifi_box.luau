-- A sci-fi supply box with rounded corners, 1.2 m wide: two halves with corner guards,
-- latches, vents, a display and handles.
-- Run it with: clai run examples/scifi_box.luau

local width, depth, radius = 1.2, 0.8, 0.08
-- Heights of the lower half, the seam and the lid
local bottom, seam, lid_bottom, top = 0.05, 0.46, 0.49, 0.74
-- The guards cover this much of each side, measured from the corner
local guard_w, guard_h = 0.19, 0.014

-- The edges between neighbouring faces, without those around all of them
local function between(faces)
  return faces:edges() - faces:outline()
end

-- Sinks faces into the surface. The corners of the recess are round.
local function recess(faces, margin, by, r, each)
  local floor, walls = faces:inset(margin, {each = each}):extrude(-by, {each = each})
  between(walls):bevel(r, {seg = 6})
  return floor
end

-- Rounds the corners of a box that are seen from the front
local function round_front(object, r)
  between(object:faces("left | right | top | bottom")):bevel(r, {seg = 6})
end

-- One half of the box. The edges at the seam stay sharp, all others become round.
local function half(name, from, to, seam_side)
  local object = box(name, {width, to - from, depth, at = {0, from, 0}, anchor = "bottom"})
  local round = object:edges() - object:faces(seam_side):edges()
  round:bevel(radius, {seg = 6})

  -- Cuts separate the corners from the middle of each side
  local x, z = width / 2 - guard_w, depth / 2 - guard_w
  for _, side in {-1, 1} do
    object:cut({side * x, 0, 0}, {1, 0, 0})
    object:cut({0, 0, side * z}, {0, 0, 1})
  end
  local corners = object:faces("!" .. seam_side):where(function(f)
    return math.abs(f.center.x) > x and math.abs(f.center.z) > z
  end)
  corners:extrude(guard_h):tag("guard")
  return object
end

local base = half("base", bottom, seam, "top")
local lid = half("lid", lid_bottom, top, "bottom")

-- The flat part of a side between the guards
local function middle(object, side)
  return object:faces(side .. " & !guard & !bevel & !wall")
end

-- Front and back: a sunken panel, with vents on its left half
for _, side in {"front", "back"} do
  local left = if side == "front" then -1 else 1
  local function is_left(f) return f.center.x * left > 0 end
  local panel = recess(middle(base, side), 0.025, 0.02, 0.03):tag("panel")
  local bounds = panel:bounds()
  panel:cut({0, 0, 0}, {1, 0, 0})
  -- The strips leave out the round corners of the panel
  local low, high, count = bounds.min.y + 0.04, bounds.max.y - 0.04, 5
  for i = 0, count do
    local y = low + (high - low) * i / count
    base:faces(side .. " & panel"):where(is_left):cut({0, y, 0}, {0, 1, 0})
  end
  local strips = base:faces(side .. " & panel", {y = {low - 0.001, high + 0.001}}):where(is_left)
  recess(strips, 0.007, 0.025, 0.012, true):tag("vent")
end

-- Left and right: a deep pocket with a bar to carry the box
for i, side in {"left", "right"} do
  local pocket = recess(middle(base, side), 0.03, 0.05, 0.04):tag("pocket")
  local bounds = pocket:bounds()
  local x = (width / 2 - 0.022) * (if side == "left" then -1 else 1)
  local bar = cylinder("bar" .. i, {r = 0.016, h = bounds.size.z + 0.01, seg = 24, at = {x, bounds.center.y + 0.05, 0}, rot = {90, 0, 0}})
  bar:faces():tag("metal")
end

-- The lid has a sunken field with ribs on both sides of a round hatch
local field = recess(middle(lid, "top"), 0.03, 0.02, 0.04):tag("panel")
local floor_y = field:center().y
for i = 0, 7 do
  local x = (0.17 + 0.065 * (i % 4)) * (if i < 4 then -1 else 1)
  local rib = box("rib" .. i + 1, {0.03, 0.03, 0.3, at = {x, floor_y, 0}})
  between(rib:faces("side")):bevel(0.014, {seg = 6})
  rib:faces("top"):outline():bevel(0.004, {seg = 4})
end
local hatch = cylinder("hatch", {r = 0.11, h = 0.03, seg = 48, at = {0, floor_y, 0}, anchor = "bottom"})
hatch:faces("top"):inset(0.02):extrude(-0.012):inset(0.02):extrude(0.008)
hatch:edges({sharp = 30}):bevel(0.003, {seg = 4})

-- Between the halves a smaller core is visible
local core = box("core", {width - 0.05, 0.1, depth - 0.05, at = {0, (seam + lid_bottom) / 2, 0}})
between(core:faces("side")):bevel(radius - 0.025, {seg = 6})

-- Latches hold the halves together
for i, x in {-0.3, 0.3} do
  local latch = box("latch" .. i, {0.11, 0.15, 0.07, at = {x, 0.505, depth / 2}})
  local lever = recess(latch:faces("front"), 0.016, 0.012, 0.01)
  lever:inset(0.004):extrude(0.018)
  round_front(latch, 0.02)
  latch:edges({sharp = 30}):bevel(0.0018, {seg = 4})
  latch:faces():tag("metal")
end

-- A light on the lid
local light = box("light", {0.34, 0.034, 0.03, at = {0, 0.59, depth / 2}})
round_front(light, 0.016)
light:faces("front"):outline():bevel(0.005, {seg = 4})
light:faces():tag("glow")

-- The display with some lines of text and three buttons below it
local panel_z = depth / 2 - 0.02
local display = box("display", {0.3, 0.17, 0.04, at = {0.19, 0.32, panel_z}})
recess(display:faces("front"), 0.014, 0.008, 0.01):tag("glow")
round_front(display, 0.02)
display:edges({sharp = 30}):bevel(0.003, {seg = 4})
for i, length in {0.22, 0.13, 0.18, 0.08} do
  local line = box("line" .. i, {length, 0.012, 0.012, at = {0.07 + length / 2, 0.395 - 0.03 * i, panel_z + 0.01}})
  line:faces():tag("glow")
end
for i = 1, 3 do
  local button = cylinder("button" .. i, {r = 0.014, h = 0.03, seg = 24, at = {0.07 + 0.05 * i, 0.19, panel_z}, rot = {90, 0, 0}})
  button:faces("top"):outline():bevel(0.004, {seg = 4})
end

-- Bolts in the guards, and feet
local index = 0
for _, x in {-1, 1} do
  for _, z in {-1, 1} do
    for _, y in {0.2, 0.38, 0.57} do
      index += 1
      local bolt = prism((if y > seam then "lid_bolt" else "bolt") .. index, {
        n = 6, r = 0.017, h = 0.02, rot = {z * 90, 0, 0},
        at = {x * (width / 2 - 0.13), y, z * (depth / 2 + guard_h)},
      })
      bolt:faces("top"):outline():bevel(0.003, {seg = 4})
    end
    local foot = cylinder("foot" .. index / 3, {r = 0.06, h = 0.06, at = {x * (width / 2 - 0.13), 0, z * (depth / 2 - 0.13)}, anchor = "bottom"})
    foot:faces("bottom"):outline():bevel(0.008, {seg = 2})
  end
end

-- Last, all sharp edges get a little rounder
for _, object in {base, lid} do
  object:edges({sharp = 30}):bevel(0.003, {seg = 4})
end

-- The lid can be opened with everything that belongs to it
local function attach(object, parts)
  for _, pattern in parts do
    for _, part in find(pattern) do part:parent(object) end
  end
end
attach(lid, {"rib*", "hatch", "latch*", "light", "lid_bolt*"})
attach(base, {"core", "bar*", "display", "line*", "button*", "foot*", "bolt*"})

print(base:stats(), lid:stats())
export("scifi_box.glb")
