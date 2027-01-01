-- An angle bracket, 8 cm wide, with screw holes, a slot and a rib. All holes are cut at once.
-- Run it with: clai run examples/bracket.luau

local width, depth, height, thick = 0.08, 0.06, 0.07, 0.006
local hole_r, head_r = 0.0025, 0.005

local bracket = box("bracket", {width, thick, depth, anchor = "bottom"})
local back = -depth / 2 + thick / 2
local wall = box("wall", {width, height, thick, at = {0, 0, back}, anchor = "bottom"})
-- The rib is a box without its upper front half
local rib_h, rib_d = 0.035, 0.03
local middle = vec(0, thick + rib_h / 2, -depth / 2 + thick + rib_d / 2)
local rib = box("rib", {thick, rib_h, rib_d, at = middle})
rib:cut(middle, {0, rib_d, rib_h}, {keep = "back"})
bracket:union({wall, rib})

-- A hole for a countersunk screw that goes down into the plate
local cutters = {}
local function screw(x, z)
  local i = #cutters + 1
  cutters[i] = cylinder("drill" .. i, {r = hole_r, h = 0.05, seg = 24, at = {x, 0, z}})
  cutters[i + 1] = cone("sink" .. i, {r = 0, r2 = head_r, h = head_r, seg = 24, at = {x, thick, z}, anchor = "top"})
end
for _, x in {-0.028, 0.028} do
  screw(x, 0.012)
end
-- The wall has a slot with round ends on each side, so that the height can be adjusted
for _, x in {-0.025, 0.025} do
  local y, half = 0.045, 0.01
  local slot = box("slot" .. #cutters, {2 * hole_r, 2 * half, 0.05, at = {x, y, back}})
  for _, side in {-1, 1} do
    slot:union(cylinder("end", {r = hole_r, h = 0.05, seg = 24, rot = {90, 0, 0}, at = {x, y + side * half, back}}))
  end
  table.insert(cutters, slot)
end
bracket:subtract(cutters):tag("hole")

bracket:edges({sharp = 40}):bevel(0.0005, {seg = 2})
print(bracket:stats())
export("bracket.glb")
