-- A ball of triangles that is cut flat from random directions
local o = ...
local size = o.size
if math.min(size.x, size.y, size.z) <= 0 then error("the size must be larger than zero", 0) end
if o.detail < 1 or o.detail > 5 then error("'detail' must be from 1 to 5", 0) end
if o.rough < 0 or o.rough > 1 then error("'rough' must be from 0 to 1", 0) end

-- The same numbers for the same seed on every computer
local state = (o.seed * 7919 + 12345) % 2147483646 + 1
local function random(from, to)
  state = state * 16807 % 2147483647
  return from + (to - from) * state / 2147483647
end
for _ = 1, 5 do random(0, 1) end

local t = (1 + math.sqrt(5)) / 2
local points = {}
local function add(x, y, z)
  local length = math.sqrt(x * x + y * y + z * z)
  table.insert(points, {x / length, y / length, z / length})
  return #points
end
for _, p in {
  {-1, t, 0}, {1, t, 0}, {-1, -t, 0}, {1, -t, 0}, {0, -1, t}, {0, 1, t}, {0, -1, -t}, {0, 1, -t},
  {t, 0, -1}, {t, 0, 1}, {-t, 0, -1}, {-t, 0, 1},
} do
  add(p[1], p[2], p[3])
end
local faces = {
  {1, 12, 6}, {1, 6, 2}, {1, 2, 8}, {1, 8, 11}, {1, 11, 12}, {2, 6, 10}, {6, 12, 5}, {12, 11, 3},
  {11, 8, 7}, {8, 2, 9}, {4, 10, 5}, {4, 5, 3}, {4, 3, 7}, {4, 7, 9}, {4, 9, 10}, {5, 10, 6},
  {3, 5, 12}, {7, 3, 11}, {9, 7, 8}, {10, 9, 2},
}
for _ = 1, o.detail do
  local middles, finer = {}, {}
  local function middle(a, b)
    local key = math.min(a, b) * 100000 + math.max(a, b)
    if not middles[key] then
      local p, q = points[a], points[b]
      middles[key] = add(p[1] + q[1], p[2] + q[2], p[3] + q[3])
    end
    return middles[key]
  end
  for _, f in faces do
    local ab, bc, ca = middle(f[1], f[2]), middle(f[2], f[3]), middle(f[3], f[1])
    table.insert(finer, {f[1], ab, ca})
    table.insert(finer, {f[2], bc, ab})
    table.insert(finer, {f[3], ca, bc})
    table.insert(finer, {ab, bc, ca})
  end
  faces = finer
end

local planes = {}
for i = 1, 14 do
  -- Spread evenly over all directions, and then moved a little
  local y = 1 - (i - 0.5) / 7
  local around = i * 2.39996 + random(-0.5, 0.5)
  y = math.clamp(y + random(-0.15, 0.15), -1, 1)
  local r = math.sqrt(1 - y * y)
  planes[i] = {r * math.cos(around), y, r * math.sin(around), random(0.62, 0.9)}
end
local offset = random(0, 200)
local low, high = {math.huge, math.huge, math.huge}, {-math.huge, -math.huge, -math.huge}
for _, p in points do
  local x, y, z = p[1], p[2], p[3]
  local radius = 1
  for _, plane in planes do
    local along = x * plane[1] + y * plane[2] + z * plane[3]
    if along > 0 then radius = math.min(radius, plane[4] / along) end
  end
  local bumps = math.noise(1.7 * x + offset, 1.7 * y, 1.7 * z) + 0.3 * math.noise(4.3 * x, 4.3 * y + offset, 4.3 * z)
  radius *= 1 + 0.5 * o.rough * bumps
  for axis = 1, 3 do
    p[axis] *= radius
    low[axis], high[axis] = math.min(low[axis], p[axis]), math.max(high[axis], p[axis])
  end
end
-- It lies on a flat side, and is exactly as large as wanted
local ground = low[2] + 0.12 * (high[2] - low[2])
low[2] = ground
local verts = {}
for i, p in points do
  local y = math.max(p[2], ground)
  verts[i] = {
    ((p[1] - low[1]) / (high[1] - low[1]) - 0.5) * size.x,
    (y - low[2]) / (high[2] - low[2]) * size.y,
    ((p[3] - low[3]) / (high[3] - low[3]) - 0.5) * size.z,
  }
end
local rock = mesh(o.name, {verts = verts, faces = faces})
rock:faces():tag("rock")
rock:faces({y = {-1, 1e-6 * size.y}}):untag():tag("bottom")
return rock:shade(30)
