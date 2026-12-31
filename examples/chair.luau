-- A wooden chair with rounded edges and a curved back, about 0.9 m high.
-- Run it with: clai run examples/chair.luau

local seat_h, seat_w, seat_d, leg = 0.45, 0.44, 0.42, 0.038
local back_h, lean = 0.92, 12
local x, z = seat_w / 2 - 0.035, seat_d / 2 - 0.035
local chair = group("chair")

-- Rounds all edges of a finished part
local function soften(part, width)
  part:edges({sharp = 30}):bevel(width, {seg = 4})
  return part
end

-- The seat has round corners and is a little hollow
local seat = box("seat", {seat_w, 0.036, seat_d, at = {0, seat_h, 0}, anchor = "top", parent = chair})
local corners = (seat:faces("front"):edges() + seat:faces("back"):edges())
  * (seat:faces("left"):edges() + seat:faces("right"):edges())
corners:bevel(0.05, {seg = 6})
seat:faces("top"):inset(0.04, {depth = -0.007})
soften(seat, 0.008)

-- The front legs get thinner towards the floor. They stand on their upper end, so that the
-- upper end of the box is at the bottom.
for i, side in {-1, 1} do
  local front = box("front_leg" .. i, {leg, seat_h - 0.02, leg, rot = {180, 0, 0}, anchor = "top", parent = chair})
  soften(front:taper(0.65), 0.005):move({side * x, 0, z}):rotate({-3, 0, side * 3}, {side * x, seat_h, z})
end

-- The back legs go on as posts that lean back from the seat on
local straight = seat_h + 0.02
local radius = (back_h - straight) / math.rad(lean)
for i, side in {-1, 1} do
  local post = box("back_leg" .. i, {leg, back_h, leg, seg = {1, 16, 1}, at = {side * x, 0, -z}, anchor = "bottom", parent = chair})
  post:bend(lean, {toward = {0, 0, -1}, range = {straight / back_h, 1}})
  soften(post, 0.005)
end

-- Three curved slats between the posts
for i, height in {0.14, 0.26, 0.38} do
  local angle = height / radius
  local y = straight + radius * math.sin(angle)
  local behind = radius * (1 - math.cos(angle))
  local slat = box("slat" .. i, {2 * x + 0.01, 0.075, 0.016, seg = {14, 1, 1}, parent = chair})
  -- The ends come forward, the middle stays 2 cm behind the posts
  slat:bend(24, {axis = "x", toward = {0, 0, 1}, center = true})
  soften(slat, 0.004):move({0, y, -z - behind - 0.02}):rotate({-math.deg(angle), 0, 0})
end

-- Rails below the seat and a stretcher on each side
for i, side in {-1, 1} do
  soften(box("side_rail" .. i, {0.02, 0.05, 2 * z, at = {side * x, seat_h - 0.055, 0}, parent = chair}), 0.003)
  soften(box("stretcher" .. i, {0.018, 0.025, 2 * z + 0.01, at = {side * (x + 0.008), 0.2, 0.005}, parent = chair}), 0.003)
  soften(box("cross_rail" .. i, {2 * x, 0.05, 0.02, at = {0, seat_h - 0.055, side * z}, parent = chair}), 0.003)
end

print("size", chair:bounds().size)
export("chair.glb")
