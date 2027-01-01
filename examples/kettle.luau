-- A kettle on a trivet: turned body and lid, a spout between round sections and a bent handle.
-- Run it with: clai run examples/kettle.luau

local base_y = 0.012

-- The body is open at the top and gets walls. Its line runs from the middle of the floor upwards
local outline = {{0, 0}, {0.085, 0}, {0.1, 0.03}, {0.092, 0.09}, {0.055, 0.135}, {0.045, 0.14}, {0.045, 0.15}}
local body = lathe("body", fillet(outline, {0, 0.015, 0.07, 0.09, 0.02, 0.005, 0}, {closed = false, steps = 16}),
  {seg = 48, caps = false, at = {0, base_y, 0}})
local _, rim = body:solidify(0.003)
rim:tag("steel")

-- The spout starts inside of the wall and gets narrower towards its tip
local function ring(r, at, tilt)
  return {circle(r, {seg = 20}), at = at, rot = {0, 90, tilt}}
end
local spout = loft("spout", {
  ring(0.03, {0.078, base_y + 0.055, 0}, 25),
  ring(0.022, {0.115, base_y + 0.08, 0}, 45),
  ring(0.015, {0.135, base_y + 0.115, 0}, 50),
  ring(0.013, {0.158, base_y + 0.137, 0}, 30),
}, {smooth = true, steps = 5})
spout:faces("end"):inset(0.002):extrude(-0.008):tag("opening")

-- The lid sits on the rim, and its knob is a part of the same line
local lid = {{0, 0}, {0.049, 0}, {0.049, 0.004}, {0.02, 0.014}, {0.006, 0.016}, {0.006, 0.024}, {0.014, 0.03}, {0.014, 0.038}, {0, 0.04}}
lathe("lid", fillet(lid, {0, 0.001, 0.001, 0.01, 0.003, 0.003, 0.003, 0.004, 0}, {closed = false}),
  {seg = 48, at = {0, base_y + 0.1495, 0}})

-- The handle arches over the lid, between two lugs
local side, top = 0.062, base_y + 0.25
pipe("bracket", {{-side, base_y + 0.118, 0}, {-side, top, 0}, {side, top, 0}, {side, base_y + 0.118, 0}},
  {r = 0.004, bend = 0.045, steps = 10})
sweep("grip", rect({0.016, 0.022}, {r = 0.007}), {{-0.028, top, 0}, {0.028, top, 0}})
  :edges({sharp = 30}):bevel(0.002, {seg = 2})

-- A wooden trivet with a pattern of holes
local holes = {circle(0.018)}
for ring, count in {6, 12} do
  for i = 1, count do
    local angle = math.rad(360 / count * i)
    local r = 0.004 + 0.036 * ring
    table.insert(holes, circle(0.01, {seg = 16, at = {r * math.cos(angle), r * math.sin(angle)}}))
  end
end
shape("trivet", circle(0.1, {seg = 64}), {depth = 0.008, holes = holes, rot = {-90, 0, 0}, at = {0, 0.008, 0}})
  :edges({sharp = 30}):bevel(0.0015, {seg = 2})
pipe("foot", {{0, 0.003, 0.09}, {0.09, 0.003, 0}, {0, 0.003, -0.09}, {-0.09, 0.003, 0}}, {r = 0.003, bend = 0.0636, closed = true, steps = 12})

print(#find("*"), "objects")
export("kettle.glb")
