-- A motor with a pair of gears on a welded frame, 17 cm wide.
-- Run it with: clai run examples/gearmotor.luau

local axis_y = 0.085 -- height of both shafts
local motor_x, wheel_x = 0.034, -0.029
local thick = 0.008

-- The frame: a base, a front plate with two bearing holes, gussets and a saddle
local frame = shape("frame", rect({0.17, 0.13}, {r = 0.01}), {depth = thick, at = {0, thick / 2, -0.059}, rot = {-90, 0, 0}})
local plate = shape("plate", fillet({{-0.08, 0}, {0.08, 0}, {0.08, 0.136}, {-0.08, 0.136}}, {0, 0, 0.012, 0.012}), {
  depth = thick,
  holes = {circle(0.012, {seg = 32, at = {motor_x, axis_y - 0.004}}), circle(0.009, {seg = 32, at = {wheel_x, axis_y - 0.004}})},
  at = {0, 0.004, -thick / 2},
})
local gusset = shape("gusset", {{0, 0}, {0.055, 0}, {0.055, 0.006}, {0.006, 0.055}, {0, 0.055}},
  {depth = 0.006, holes = {circle(0.008, {seg = 24, at = {0.018, 0.018}})}, at = {0.075, 0.006, -0.006}, rot = {0, 90, 0}})
local other = gusset:duplicate("gusset2"):position({-0.075, 0.006, -0.006})
local saddle = box("saddle", {0.053, 0.062, 0.012, at = {motor_x, 0.035, -0.09}})
saddle:subtract(cylinder("bed", {r = 0.038, h = 0.1, seg = 64, rot = {90, 0, 0}, at = {motor_x, axis_y, -0.09}}))
frame:union({plate, gusset, other, saddle})
-- Slots for the screws come last, so that no edges between them and the rim are in the way
local slots = {}
for _, x in {-0.061, 0.061} do
  for _, z in {-0.107, -0.018} do
    local outline = rect({0.014, 0.007}, {r = 0.0035})
    table.insert(slots, shape("slot" .. #slots, outline, {depth = 0.03, at = {x, 0, z}, rot = {-90, 0, 0}}))
  end
end
frame:subtract(slots)
frame:edges({sharp = 40}):bevel(0.0006, {seg = 2})

-- The motor points to the back. Its slots, ribs and name plate follow the round body
local motor = lathe("motor", fillet({{0, 0}, {0.042, 0}, {0.042, 0.006}, {0.038, 0.006}, {0.038, 0.098}, {0.04, 0.098}, {0.04, 0.118}, {0, 0.118}},
  {0, 0.001, 0.001, 0, 0, 0.001, 0.008, 0}, {closed = false}),
  {seg = 64, at = {motor_x, axis_y, -thick}, rot = {-90, 0, 0}})
local slot = shape("slot", rect({0.004, 0.011}, {r = 0.002}), {depth = 0.008, at = {0, 0.1055, 0.04}, parent = motor})
motor:subtract(slot:array_around(20)):tag("slot")
local rib = box("ribs", {0.0016, 0.084, 0.007, at = {0, 0.052, 0.0395}, parent = motor})
rib:edges({sharp = 30}):bevel(0.0005)
rib:rotate({0, 125, 0}, {0, 0, 0}):array_around(15, {angle = 190, join = true})
local label = shape("label", rect({0.05, 0.026}, {r = 0.003}), {
  depth = 0.0016,
  holes = {circle(0.0012, {at = {-0.021, 0}}), circle(0.0012, {at = {0.021, 0}})},
  at = {0.15, axis_y, -0.06}, rot = {0, 90, 0},
})
label:wrap(motor)

-- The box for the wires has a lid, and its cable leaves through a gland
local wires = box("wires", {0.04, 0.024, 0.044, at = {motor_x, axis_y + 0.047, -0.06}})
local corners = wires:faces("left | right"):edges() * wires:faces("front | back"):edges()
corners:bevel(0.005, {seg = 5})
wires:faces("top"):edges():bevel(0.0008, {seg = 2})
wires:cut({0, axis_y + 0.053, 0}, {0, 1, 0}):groove(0.0012, 0.0012)
bolt("lid_screw1", {r = 0.0013, head = "flat", at = {0.0155, 0.01203, 0.0175}, parent = wires}):array_around(4)
local gland = group("gland", {at = {0.0195, -0.003, 0}, rot = {0, 0, -90}, parent = wires})
thread("gland_thread", {r = 0.0055, h = 0.006, pitch = 0.0012, anchor = "bottom", parent = gland})
prism("gland_nut", {n = 6, r = 0.0075, h = 0.005, at = {0, 0.004, 0}, anchor = "bottom", parent = gland})
  :edges({sharp = 30}):bevel(0.0005)
lathe("gland_cap", fillet({{0, 0}, {0.0058, 0}, {0.0058, 0.005}, {0, 0.005}}, {0, 0, 0.0025, 0}, {closed = false}),
  {at = {0, 0.009, 0}, parent = gland})
local from = vec(motor_x + 0.031, axis_y + 0.044, -0.06)
pipe("cable", {from, from + vec(0.045, 0, 0), from + vec(0.045, -0.126, 0), from + vec(0.045, -0.126, 0.08)}, {r = 0.003, bend = 0.03, seg = 12, steps = 8})

-- The gears have the same size of teeth and touch where the sum of both radii is the distance
local gears = group("gears", {at = {0, axis_y, 0.014}, rot = {90, 0, 0}})
local pinion = gear("pinion", {teeth = 12, r = 0.018, h = 0.012, bore = 0.005, at = {motor_x, 0, 0}, parent = gears})
local wheel = gear("wheel", {teeth = 30, r = 0.045, h = 0.012, bore = 0.007, at = {wheel_x, 0, 0}, parent = gears})
wheel:subtract(cylinder("hole", {r = 0.0085, h = 0.03, at = {wheel_x, 0, -0.025}, parent = gears}):array_around(5, {around = {wheel_x, 0, 0}}))
for _, part in {pinion, wheel} do
  part:edges({sharp = 50}):bevel(0.0004)
end
for i, place in {{motor_x, 0.005}, {wheel_x, 0.007}} do
  local x, r = place[1], place[2]
  cylinder("shaft" .. i, {r = r, h = 0.034, at = {x, -0.009, 0}, parent = gears}):edges({sharp = 30}):bevel(0.0006)
  cylinder("washer" .. i, {r = r + 0.0035, h = 0.0015, at = {x, 0.008, 0}, parent = gears}):edges({sharp = 30}):bevel(0.0003)
  bolt("nut" .. i, {r = r * 0.6, at = {x, 0.00872, 0}, parent = gears})
end

bolt("mount1", {r = 0.0021, head = "socket", at = {motor_x + 0.0215, axis_y + 0.0215, 0}, rot = {90, 0, 0}})
  :array_around(4, {axis = "z", around = {motor_x, axis_y, 0}})
handle("grip", {w = 0.07, h = 0.022, r = 0.0025, foot = 0.0033, at = {wheel_x, 0.14, -thick / 2}})

print(#find("*"), "objects")
export("gearmotor.glb")
