-- Posts at the points and between them, a rail on top, and something that fills the fields
local o = ...
local points, h, r, closed = o.points, o.h, o.r, o.closed
for i, p in points do points[i] = vec(p[1], p[2], p[3]) end
if h <= 0 or r <= 0 or o.gap <= 0 or o.every <= 0 then
  error("'h', 'r', 'gap' and 'every' must be larger than zero", 0)
end
if #points < 2 then error("'points' needs at least two points", 0) end
if h < 8 * r then error("'r' is too large for this height", 0) end
if #points > 2 and vector.magnitude(points[1] - points[#points]) < 0.0001 then
  table.remove(points)
  closed = true
end
local result
local function add(part, tag)
  part:faces():untag():tag(tag)
  if result then result:join(part) else result = part end
end
local function name() return if result then o.name .. "~part" else o.name end
local function line(height)
  local path = {}
  for i, p in points do path[i] = p + vec(0, height, 0) end
  return path
end

local is_fence = o.style == "pickets"
local post_h = if is_fence then h else h - r
local count = #points
for i = 1, if closed then count else count - 1 do
  local a, b = points[i], points[i % count + 1]
  local way = b - a
  local length = math.sqrt(way.x * way.x + way.z * way.z)
  if length < 4 * r then error(`points {i} and {i % count + 1} are too close together`, 0) end
  local turn = {0, math.deg(math.atan2(-way.z, way.x)), 0}
  local ahead = way / length
  local bays = math.max(1, math.ceil(length / o.every - 0.01))
  -- The last point of an open line has a post as well
  local posts = if closed or i < count - 1 then bays else bays + 1
  local post = box(name(), {2 * r, post_h, 2 * r, at = a, rot = turn, anchor = "bottom"})
  if posts > 1 then post:array(posts, way / bays, {join = true, weld = 0}) end
  add(post, "post")

  local bay = length / bays
  for k = 0, bays - 1 do
    local from = a + ahead * (k * bay + r)
    local free = bay - 2 * r
    if o.style == "bars" or is_fence then
      local size = if is_fence then math.min(0.08, 0.7 * o.gap) else 0.8 * r
      local bars = math.max(1, math.round(free / o.gap) - (if is_fence then 0 else 1))
      local step = free / (if is_fence then bars else bars + 1)
      local first = from + ahead * (if is_fence then step / 2 else step)
      local bar
      if is_fence then
        -- Boards with a tip, in front of the rails
        local top = h - 0.5 * size
        local board = {{size / 2, 0.05}, {size / 2, top}, {0, h}, {-size / 2, top}, {-size / 2, 0.05}}
        local front = vec(-ahead.z, 0, ahead.x) * (0.6 * r + 0.009)
        bar = shape(name(), board, {depth = 0.018, at = first + front, rot = turn})
      else
        local middle = (0.1 + post_h) / 2
        bar = box(name(), {size, post_h - 0.1, size, at = first + vec(0, middle, 0), rot = turn})
      end
      if bars > 1 then bar:array(bars, ahead * step, {join = true, weld = 0}) end
      add(bar, if is_fence then "picket" else "bar")
    elseif o.style == "glass" then
      -- A sheet with upright sides, also on stairs
      local space = math.min(0.02, free / 10)
      local start, finish = from + ahead * space, from + ahead * (free - space)
      local side = vec(-ahead.z, 0, ahead.x) * 0.005
      local verts = {}
      for _, p in {start, finish} do
        for _, y in {0.08, h - 2 * r - 0.02} do
          table.insert(verts, p + vec(0, y, 0) + side)
          table.insert(verts, p + vec(0, y, 0) - side)
        end
      end
      add(mesh(name(), {verts = verts, faces = {
        {1, 5, 7, 3}, {6, 2, 4, 8}, {3, 7, 8, 4}, {5, 1, 2, 6}, {2, 1, 3, 4}, {5, 6, 8, 7},
      }}), "glass")
    end
  end
end

local function rail(height, width, thick)
  add(sweep(name(), rect({width, thick}), line(height), {closed = closed}), "rail")
end
if is_fence then
  rail(0.2 * h, 1.2 * r, 2 * r)
  rail(0.75 * h, 1.2 * r, 2 * r)
else
  rail(h - r, 3 * r, 2 * r)
  if o.style == "bars" then
    rail(0.1, 1.2 * r, 1.2 * r)
  elseif o.style == "rails" then
    local rails = math.max(1, math.round((h - 2 * r) / o.gap) - 1)
    for i = 1, rails do rail((h - 2 * r) * i / (rails + 1), 0.8 * r, 0.8 * r) end
  end
end
-- The first post is turned and stands somewhere else
return result:apply():pivot({0, 0, 0})
