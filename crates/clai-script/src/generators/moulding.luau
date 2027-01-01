-- Profiles as {distance from the wall, height}, both from 0 to 1, from the bottom to the top
local o = ...
local points, closed = o.points, o.closed
if o.w <= 0 or o.h <= 0 then error("'w' and 'h' must be larger than zero", 0) end
if #points > 2 then
  local a, b = points[1], points[#points]
  if math.abs(a[1] - b[1]) + math.abs(a[2] - b[2]) + math.abs(a[3] - b[3]) < 1e-6 then
    table.remove(points)
    closed = true
  end
end
if #points < 2 then error("'points' has too few points", 0) end

local line = {}
local function arc(x, y, rx, ry, from, to)
  for i = 0, 6 do
    local angle = math.rad(from + (to - from) * i / 6)
    table.insert(line, {x + rx * math.cos(angle), y + ry * math.sin(angle)})
  end
end
if o.profile == "cornice" then
  -- A hollow, a step and a bulge, wider towards the top
  table.insert(line, {0.12, 0})
  table.insert(line, {0.12, 0.12})
  arc(0.5, 0.12, 0.34, 0.34, 180, 90)
  arc(0.5, 0.82, 0.38, 0.28, -90, 0)
  table.insert(line, {1, 0.82})
  table.insert(line, {1, 1})
elseif o.profile == "skirting" then
  table.insert(line, {1, 0})
  table.insert(line, {1, 0.62})
  arc(0.45, 0.66, 0.45, 0.2, 0, 90)
  table.insert(line, {0.45, 0.9})
  table.insert(line, {0.3, 1})
elseif o.profile == "round" then
  for i = 0, 10 do
    local angle = math.pi * (i / 10 - 0.5)
    table.insert(line, {0.3 + 0.7 * math.cos(angle), 0.5 + 0.5 * math.sin(angle)})
  end
else
  line = {{0.35, 0}, {0.35, 0.33}, {0.7, 0.33}, {0.7, 0.67}, {1, 0.67}, {1, 1}}
end
table.insert(line, {0, 1})
table.insert(line, {0, 0})

-- The outside is where walls have it
local area = 0
if closed then
  for i, a in points do
    local b = points[i % #points + 1]
    area += a[1] * b[3] - b[1] * a[3]
  end
end
local side = if closed and area > 0 then -1 else 1
if o.side == "inside" then side = -side end
-- Outlines have x to the left of the path
for i, p in line do line[i] = {-side * (o.offset + p[1] * o.w), p[2] * o.h} end
local moulding = sweep(o.name, line, points, {closed = closed})
local ends = if closed then nil else moulding:faces("start | end")
moulding:faces():untag():tag("moulding")
if ends then ends:untag():tag("end") end
return moulding
