-- A fire hydrant as a game asset: one clean mesh with bolts and a chain, checked against what it
-- shall be like, and exported with levels of detail and collision hulls.
-- Run it with: clai run examples/hydrant.luau

-- The body is turned in one piece: foot, flange, barrel, collar and dome
local outline = {
  {0, 0}, {0.17, 0}, {0.17, 0.03}, {0.115, 0.045}, {0.105, 0.09}, {0.105, 0.52},
  {0.135, 0.53}, {0.135, 0.56}, {0.118, 0.57}, {0.1, 0.64}, {0.05, 0.69}, {0, 0.7},
}
local hydrant = lathe("hydrant", fillet(outline,
  {0, 0.006, 0.006, 0.015, 0.03, 0.01, 0.006, 0.006, 0.01, 0.05, 0.04, 0}, {closed = false, steps = 6}), {seg = 48})

-- A large outlet to the front and two small ones to the sides, each with a cap on a flange
local function outlet(name, r, turn)
  local size = {{0, 0}, {r, 0}, {r, 0.15}, {r + 0.016, 0.155}, {r + 0.016, 0.175}, {r - 0.006, 0.18}, {r - 0.012, 0.2}, {0, 0.2}}
  local part = lathe(name, fillet(size, {0, 0, 0.004, 0.003, 0.003, 0.003, 0.004, 0}, {closed = false, steps = 3}),
    {seg = 32, at = {0, 0.4, 0}, rot = {90, turn, 0}})
  part:faces("top"):tag("cap")
  return part
end
local outlets = {outlet("front", 0.06, 0), outlet("right", 0.042, 90), outlet("left", 0.042, -90)}
hydrant:union(outlets)

-- Five-sided nuts, as on real hydrants, which need a special key
local function nut(name, r, options)
  local part = prism(name, {n = 5, r = r, h = 0.04, at = options.at, rot = options.rot, anchor = "bottom"})
  part:edges({sharp = 30}):bevel(0.002)
  return part
end
hydrant:union({
  nut("nut_top", 0.022, {at = {0, 0.69, 0}}),
  nut("nut_front", 0.018, {at = {0, 0.4, 0.19}, rot = {90, 0, 0}}),
  nut("nut_right", 0.015, {at = {0.19, 0.4, 0}, rot = {90, 90, 0}}),
  nut("nut_left", 0.015, {at = {-0.19, 0.4, 0}, rot = {90, -90, 0}}),
})
hydrant:faces("cap | nut*"):tag("mat.steel")

-- Bolts on the foot are separate objects, so the engine draws one mesh eight times
local bolts = bolt("bolt", {r = 0.008, at = {0.145, 0.0375, 0}, parent = hydrant}):array_around(8, {linked = true})

-- What the model shall be like. Everything that differs would be a warning
expect(hydrant, {size = {0.46, 0.73, 0.4}, tolerance = 0.02, tris = 12000, connected = true, clean = true})

print(export_game("hydrant.glb", hydrant, {lods = {0.5, 0.2, 0.05}, hulls = 6}))
