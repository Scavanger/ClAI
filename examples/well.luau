-- A stone well with a roof, a crank and a bucket, about 2.8 m high.
-- Run it with: clai run examples/well.luau

-- Rows of stones, each one turned by half a stone
local ring_r, stone_h, rows, per_row = 0.75, 0.2, 4, 14
local wall = group("wall")
for row = 1, rows do
  for i = 1, per_row do
    local width = 2 * math.pi * ring_r / per_row - 0.015
    local stone = box("stone" .. row .. "_" .. i, {width, stone_h - 0.012, 0.26, parent = wall})
    -- Slightly different depths make the wall look less perfect
    stone:move({0, (row - 0.5) * stone_h, ring_r + math.random(-10, 10) / 1000})
    stone:rotate({0, (i + row / 2) * 360 / per_row, 0}, {0, 0, 0})
  end
end
local wall_h = rows * stone_h
-- Mortar behind the joints, seen from inside and outside
cylinder("mortar_in", {r = ring_r - 0.08, h = wall_h - 0.03, seg = 28, caps = false, anchor = "bottom", parent = wall}):flip()
cylinder("mortar_out", {r = ring_r + 0.06, h = wall_h - 0.03, seg = 28, caps = false, anchor = "bottom", parent = wall})
cylinder("water", {r = ring_r - 0.08, h = 0.35, seg = 28, anchor = "bottom", parent = wall}):faces("top"):tag("water")

-- Two posts carry the roof
local frame = group("frame")
local post_x, post_h = ring_r + 0.22, 2.0
for i, x in {-post_x, post_x} do
  box("post" .. i, {0.14, post_h, 0.14, at = {x, 0, 0}, anchor = "bottom", parent = frame})
end
box("beam", {2 * post_x + 0.5, 0.12, 0.12, at = {0, post_h, 0}, anchor = "bottom", parent = frame})
local ridge_y = post_h + 0.75
for i, x in {-post_x, post_x} do
  box("king_post" .. i, {0.1, ridge_y - post_h - 0.18, 0.1, at = {x, post_h + 0.12, 0}, anchor = "bottom", parent = frame})
end

-- The roof is made of planks that overlap from top to bottom
local roof = group("roof", {}, {at = {0, ridge_y, 0}})
local planks, plank_w, slope = 5, 0.2, 38
for side = 1, 2 do
  local half = group("roof_side" .. side, {}, {parent = roof})
  for i = 1, planks do
    local plank = box("plank" .. side .. "_" .. i, {2.5, 0.035, plank_w + 0.04, parent = half})
    plank:move({0, -0.012 * i, (i - 0.5) * plank_w}):rotate({4, 0, 0})
  end
  -- Rafters below the planks, in line with the posts
  for i, x in {-post_x, post_x} do
    box("rafter" .. side .. "_" .. i, {0.1, 0.08, planks * plank_w, at = {x, -0.125, planks * plank_w / 2}, parent = half})
  end
  half:rotate({slope, (side - 1) * 180, 0})
end
box("ridge", {2.56, 0.05, 0.14, at = {0, 0.03, 0}, parent = roof})

-- Drum with rope and a crank on the right
local winch = group("winch", {}, {at = {0, 1.45, 0}})
cylinder("drum", {r = 0.08, h = 2 * post_x - 0.16, seg = 20, rot = {0, 0, 90}, parent = winch})
cylinder("axle", {r = 0.03, h = 2 * post_x + 0.5, seg = 12, rot = {0, 0, 90}, parent = winch})
for i = 1, 7 do
  torus("coil" .. i, {r = 0.09, tube = 0.014, seg = 20, tseg = 6, at = {(i - 4) * 0.028, 0, 0}, rot = {0, 0, 90}, parent = winch})
end
box("crank_arm", {0.04, 0.34, 0.05, at = {post_x + 0.25, -0.15, 0}, parent = winch})
cylinder("crank_grip", {r = 0.022, h = 0.2, seg = 12, at = {post_x + 0.35, -0.3, 0}, rot = {0, 0, 90}, parent = winch})

-- The bucket hangs on the rope
local bucket = group("bucket", {}, {at = {0, 0.95, 0.09}})
cone("bucket_body", {r = 0.12, r2 = 0.16, h = 0.28, seg = 20, anchor = "bottom", parent = bucket}):faces("top"):tag("water")
for i, y in {0.05, 0.23} do
  torus("hoop" .. i, {r = 0.122 + 0.143 * y, tube = 0.009, seg = 20, tseg = 6, at = {0, y, 0}, parent = bucket})
end
cylinder("rope", {r = 0.012, h = 0.24, seg = 8, at = {0, 0.27, 0}, anchor = "bottom", parent = bucket})

print("size", group("well", {wall, frame, roof, winch, bucket}):bounds().size)
export("well.glb")
