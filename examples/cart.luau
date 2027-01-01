-- A hand cart for the garden: a tub made from sheet metal, and two wheels with spokes.
-- Run it with: clai run examples/cart.luau

local wheel_r, axle_y, track = 0.2, 0.2, 0.31

-- The tub is an open box whose walls lean outwards. Only its right half is modelled.
local tub = box("tub", {0.25, 0.24, 0.8, at = {0.125, 0.4, 0}, seg = {1, 1, 2}})
tub:faces("top"):delete()
tub:edges({border = true}):scale({1.2, 1, 1.15}, {0, 0.52, 0})
tub:verts({y = {0.5, 0.6}, z = {0.3, 1}}):move({0, 0.03, 0.06})
tub:mirror("x")
tub:edges({sharp = 30}):bevel(0.03, {seg = 3})
local inside, rim = tub:solidify(0.004)
rim:extrude(0.012, {dir = {0, 1, 0}})
inside:tag("paint")

-- Rivets along the upper edge of both sides
local low, high = vec(0.292, 0.495, -0.38), vec(0.292, 0.505, 0.38)
local rivets = sphere("rivet1", {r = 0.006, seg = 12, rings = 6}):array_along({low, high}, {count = 9})
for i, rivet in rivets do
  rivet:mirror("x", {name = "rivet" .. (9 + i)})
end

-- One wheel lies in the YZ plane, the other one is its mirror image
local wheel = group("wheel1"):position({track, axle_y, 0})
torus("tyre1", {r = wheel_r - 0.022, tube = 0.022, seg = 40, tseg = 12, rot = {0, 0, 90}, parent = wheel})
local felly = cylinder("felly1", {r = wheel_r - 0.036, h = 0.03, seg = 40, caps = false, rot = {0, 0, 90}, parent = wheel})
felly:solidify(0.006)
cylinder("hub1", {r = 0.022, h = 0.07, seg = 20, rot = {0, 0, 90}, parent = wheel}):edges({sharp = 30}):bevel(0.004, {seg = 2})
-- All spokes are one mesh
cylinder("spokes1", {r = 0.005, h = 0.15, seg = 10, at = {0, 0.09, 0}, parent = wheel})
  :array_around(10, {axis = "x", join = true})
wheel:mirror("x", {name = "wheel2"})


-- Two brackets below the tub carry the axle. Each has an eye around the axle and a bolted flange
local floor_y, bracket_x = 0.28, 0.17
cylinder("axle", {r = 0.01, h = 2 * track + 0.1, seg = 16, at = {0, axle_y, 0}, rot = {0, 0, 90}})
local mount = group("mount1")
local height = floor_y - axle_y
local bracket = box("bracket1", {0.012, height, 0.1, at = {bracket_x, axle_y, 0}, anchor = "bottom", parent = mount})
bracket:faces("bottom"):scale({1, 1, 0.4})
local eye = cylinder("eye", {r = 0.022, h = 0.03, seg = 24, at = {bracket_x, axle_y, 0}, rot = {0, 0, 90}})
local flange = box("flange", {0.06, 0.008, 0.14, at = {bracket_x, floor_y + 0.001, 0}, anchor = "top"})
for _, part in {eye, flange} do
  part:edges({sharp = 30}):bevel(0.0015, {seg = 2})
end
bracket:union({eye, flange})
for i, x in {bracket_x - 0.019, bracket_x + 0.019} do
  cylinder("bolt" .. (2 * i - 1), {r = 0.006, h = 0.008, seg = 6, at = {x, floor_y - 0.009, -0.055}, parent = mount})
    :array(2, {0, 0, 0.11})
end
mount:mirror("x", {name = "mount2"})

-- A bent tube as the handle, and a leg that keeps the cart level
local handle = cylinder("handle", {r = 0.013, h = 0.06, seg = 16, at = {0.2, 0.44, -0.468}, rot = {-90, 0, 0}})
handle:faces("top"):extrude_along({{0.2, 0.47, -0.55}, {0.2, 0.62, -0.78}, {0.18, 0.64, -0.81}, {0, 0.64, -0.81}})
handle:mirror("x")
box("leg", {0.04, 0.282, 0.02, at = {0.12, 0, -0.3}, anchor = "bottom"}):mirror("x", {name = "leg2"})

print(#find("*"), "objects")
export("cart.glb")
