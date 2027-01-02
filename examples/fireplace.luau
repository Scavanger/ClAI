-- A brick fireplace with a wooden mantel, logs, a vase and a picture, 1.6 m wide. Bricks and
-- wood are textures that repeat, everything else has its own image.
-- Run it with: clai run examples/fireplace.luau

local width, depth, height = 1.6, 0.5, 1.15
local opening_w, opening_h = 0.8, 0.7
local brick, wood = 1.0, 1.2 -- metres that one texture covers

local fireplace = group("fireplace")

-- The chimney breast goes up to the ceiling and has an arched opening
local breast = box("breast", {width, height, depth, at = {0, 0.06, 0}, anchor = "bottom", parent = fireplace})
local chimney = box("chimney", {width * 0.75, 1.5, depth * 0.7, at = {0, height + 0.05, -depth * 0.15}, anchor = "bottom"})
breast:union(chimney)
local rise = 0.12
local outline = {{-opening_w / 2, 0}, {opening_w / 2, 0}}
for i = 0, 16 do
  local t = i / 16
  table.insert(outline, {opening_w / 2 - t * opening_w, opening_h - rise * (2 * t - 1) ^ 2})
end
local hole = shape("hole", outline, {depth = depth, at = {0, 0.06, 0.08}})
breast:subtract(hole):tag("firebox")
breast:edges({sharp = 30}):bevel(0.006, {seg = 2})
breast:faces():tag("mat.brick")
-- Bricks continue around the corners and have the same size everywhere
breast:project("box", {size = brick})

-- Ashlar around the opening
local stones = 9
local arch_r = (opening_w ^ 2 / 4 + rise ^ 2) / (2 * rise)
local half_angle = math.deg(math.asin(opening_w / 2 / arch_r))
for i = 1, stones do
  local angle = ((i - 0.5) / stones * 2 - 1) * half_angle
  local w = 2 * math.pi * arch_r * half_angle / 180 / stones
  local size = if i == (stones + 1) / 2 then 0.2 else 0.15
  local stone = box("stone" .. i, {w * 1.04, size, 0.05, at = {0, 0.06 + opening_h - arch_r, depth / 2}, parent = fireplace})
  stone:move(vec(math.sin(math.rad(angle)), math.cos(math.rad(angle)), 0) * (arch_r + size / 2)):rotate({0, 0, -angle})
  stone:edges({sharp = 30}):bevel(0.008, {seg = 2})
  stone:faces():tag("mat.stone")
  stone:unwrap()
end

local hearth = box("hearth", {width + 0.2, 0.07, depth + 0.45, at = {0, 0, 0.15}, anchor = "bottom", parent = fireplace})
hearth:edges({sharp = 30}):bevel(0.008, {seg = 2})
hearth:faces():tag("mat.stone")
hearth:unwrap()

-- The mantel is a beam on two brackets. The grain follows the longest side of each part.
local mantel = box("mantel", {width + 0.16, 0.09, depth + 0.1, at = {0, height + 0.05, 0.06}, anchor = "bottom", parent = fireplace})
mantel:edges({sharp = 30}):bevel(0.01, {seg = 3})
for i, x in {-0.62, 0.62} do
  local bracket = box("bracket" .. i, {0.09, 0.24, 0.1, at = {x, height + 0.055, depth / 2 + 0.045}, anchor = "top", parent = fireplace})
  local corner = bracket:faces("bottom"):edges() * bracket:faces("front"):edges()
  corner:bevel(0.07, {seg = 6})
  bracket:edges({sharp = 30}):bevel(0.006, {seg = 2})
end
for _, part in {mantel, get("bracket1"), get("bracket2")} do
  part:faces():tag("mat.wood")
  part:unwrap({size = wood})
end

-- Logs, whose seams are turned towards the wall and the ground
local logs = group("logs", {parent = fireplace})
for i, log in {{-0.13, 0.125, 0.06}, {0.0, 0.125, 0.065}, {0.13, 0.125, 0.055}, {0.02, 0.235, 0.06}} do
  local x, y, r = table.unpack(log)
  local part = cylinder("log" .. i, {r = r, h = 0.3 + 0.03 * i, seg = 18, hseg = 3, at = {x, y, 0.1}, rot = {90, 0, 0}, parent = logs})
  part:edges({sharp = 30}):bevel(0.004)
  part:faces():tag("mat.bark")
  part:faces("top | bottom"):untag("mat.bark"):tag("mat.wood")
  part:unwrap()
end

-- A vase, cut where the wall hides it
local top = height + 0.14
local vase = lathe("vase", {{0, 0}, {0.05, 0}, {0.075, 0.07}, {0.07, 0.14}, {0.03, 0.2}, {0.035, 0.24}, {0.028, 0.24}, {0.024, 0.2}, {0.062, 0.14}, {0.066, 0.07}, {0.045, 0.01}, {0, 0.01}}, {seg = 32, at = {-0.55, top, 0.17}, parent = fireplace})
vase:faces():tag("mat.glaze")
vase:unwrap()

-- The picture fills its frame exactly once
local frame = box("frame", {0.5, 0.65, 0.03, at = {0, top + 0.55, depth * 0.2 + 0.012}, parent = fireplace})
local canvas = frame:faces("front"):inset(0.045):extrude(-0.012)
frame:edges({sharp = 30}):bevel(0.004, {seg = 2})
frame:faces():tag("mat.gold")
frame:unwrap()
frame:faces({near = {0, top + 0.55, depth / 2}}):untag("mat.gold"):tag("mat.picture"):project("plane")

expect(fireplace, {connected = true, clean = true})
export("fireplace.glb")
