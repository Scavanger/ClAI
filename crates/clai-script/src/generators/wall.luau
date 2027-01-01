-- Both sides of a wall are lines beside the given one, and each pair of them meets at the corners
local o = ...
local points, closed, h, depth = o.points, o.closed, o.h, o.depth
if h <= 0 or depth <= 0 then error("'h' and 'depth' must be larger than zero", 0) end
local function distance(a, b) return math.sqrt((a[1] - b[1]) ^ 2 + (a[3] - b[3]) ^ 2) end
if #points > 2 and distance(points[1], points[#points]) < 1e-6 then
  table.remove(points)
  closed = true
end
local count = #points
if count < (if closed then 3 else 2) then error("'points' has too few points", 0) end

-- For each part of the wall, its direction. Looking along it, {-z, x} is to the right
local parts = if closed then count else count - 1
local ways, area = {}, 0
for i = 1, parts do
  local a, b = points[i], points[i % count + 1]
  local length = distance(a, b)
  if math.abs(a[2] - b[2]) > 1e-6 then error("all points must have the same height", 0) end
  if length < 1e-6 then error(`points {i} and {i % count + 1} are the same`, 0) end
  ways[i] = {(b[1] - a[1]) / length, (b[3] - a[3]) / length}
  area += a[1] * b[3] - b[1] * a[3]
end
-- The outside is on the right, unless the line runs around a room the other way
local side = if closed and area > 0 then -1 else 1

-- Distances from the line to both sides of the wall, positive to the outside
local outer = if o.line == "outside" then 0 elseif o.line == "inside" then depth else depth / 2
local inner = outer - depth

local verts, faces = {}, {}
for i, p in points do
  local before = ways[if i > 1 then i - 1 else parts] or ways[i]
  local after = ways[i] or before
  if not closed and i == 1 then before = after end
  -- The corner is where the sides of both parts meet
  local x, z = -before[2] - after[2], before[1] + after[1]
  local scale = 1 + before[1] * after[1] + before[2] * after[2]
  if scale < 0.05 then error(`the wall turns back on itself at point {i}`, 0) end
  for _, y in {p[2], p[2] + h} do
    for _, offset in {outer, inner} do
      local by = side * offset / scale
      table.insert(verts, {p[1] + x * by, y, p[3] + z * by})
    end
  end
end

local function add(a, b, c, d)
  table.insert(faces, if side > 0 then {a, b, c, d} else {d, c, b, a})
end
for i = 1, parts do
  -- Outside at the bottom, inside at the bottom, and the same at the top
  local a, b = 4 * (i - 1), 4 * (i % count)
  add(a + 1, b + 1, b + 3, a + 3)
  add(b + 2, a + 2, a + 4, b + 4)
  add(a + 3, b + 3, b + 4, a + 4)
  add(b + 1, a + 1, a + 2, b + 2)
end
if not closed then
  local last = 4 * (count - 1)
  add(1, 3, 4, 2)
  add(last + 2, last + 4, last + 3, last + 1)
end
local wall = mesh(o.name, {verts = verts, faces = faces})
local names = {"outside", "inside", "top", "bottom"}
for i, name in names do
  wall:faces():where(function(_, face) return face <= 4 * parts and (face - 1) % 4 + 1 == i end):tag(name)
end
if not closed then
  wall:faces():where(function(_, face) return face > 4 * parts end):tag("end")
end
return wall
