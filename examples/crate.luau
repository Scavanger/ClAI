-- A wooden crate with panels made of boards, iron corners and rope handles, 1 m wide.
-- Run it with: clai run examples/crate.luau

local size = vec(1.0, 0.7, 0.7)
local frame_w, recess, board_w = 0.08, 0.03, 0.12

local crate = box("crate", {size = size, anchor = "bottom"})
crate:faces():tag("wood")

-- A recessed panel on each side. The edges are bevelled while there are only a few.
local sides = {"front", "back", "left", "right", "top"}
for _, side in sides do
  local panel = crate:faces(side):inset(frame_w):extrude(-recess)
  panel:tag("panel")
end
crate:edges({sharp = 30}):bevel(0.008, {seg = 4})

-- Each panel is cut into boards with a gap between them
for _, side in sides do
  local panel = crate:faces(side .. " & panel")
  local bounds = panel:bounds()
  -- The boards lie next to each other along the longer horizontal side
  local along = if bounds.size.x > bounds.size.z then vec(1, 0, 0) else vec(0, 0, 1)
  local length = math.max(bounds.size.x, bounds.size.z)
  local count = math.round(length / board_w)
  for i = 1, count - 1 do
    local at = bounds.center + along * ((i / count - 0.5) * length)
    crate:faces(side .. " & panel"):cut(at, along)
  end
  local boards = crate:faces(side .. " & panel"):inset(0.003, {each = true}):extrude(0.01, {each = true})
  boards:outline():bevel(0.002)
end

-- Iron corners reach a little over the wood
local iron = group("iron")
local corner_size, over = 0.13, 0.006
local index = 0
for _, x in {-1, 1} do
  for _, y in {0, 1} do
    for _, z in {-1, 1} do
      index += 1
      local at = vec(x * size.x / 2, y * size.y, z * size.z / 2)
      local inwards = vec(-x, 1 - 2 * y, -z)
      local half = corner_size / 2 - over
      local corner = box("corner" .. index, {corner_size, at = at + inwards * half, parent = iron})
      -- Cut off the part inside the crate, so that a triangle remains on each side
      corner:cut(at + inwards * (corner_size * 0.52), inwards, {keep = "back"})
      corner:edges({sharp = 30}):bevel(0.004, {seg = 4})
      corner:faces():tag("iron")
    end
  end
end

-- Handles on the left and right: a bent rope
for i, x in {-1, 1} do
  local rope = cylinder("rope" .. i, {r = 0.014, h = 0.34, seg = 16, hseg = 20, at = {x * (size.x / 2 - 0.02), 0.42, 0}, rot = {90, 0, 0}})
  rope:bend(170, {toward = {-x, 0, 0}, center = true})
  -- The middle hangs outside, the ends go into the wood
  rope:move({x * 0.09, 0, 0}):rotate({0, 0, -x * 50}, {x * (size.x / 2 - 0.02), 0.42, 0})
  rope:faces():tag("rope")
end

-- Texture coordinates come last, when the shape is done
for _, object in {crate, iron, get("rope1"), get("rope2")} do
  object:unwrap()
end

print(crate:stats(), "size", crate:bounds().size)
export("crate.glb")
