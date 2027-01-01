-- The object is at the bottom middle on the outside of the wall. The leaves are objects below it
-- with their position at the hinge, so that they can be turned
local o = ...
local w, h, deep, width, thick = o.size[1], o.size[2], o.depth, o.frame, o.leaf
if w <= 0 or h <= 0 or deep <= 0 or width <= 0 or thick <= 0 then
  error("the size, 'frame', 'depth' and 'leaf' must be larger than zero", 0)
end
if thick > deep then error("'leaf' must not be larger than 'depth'", 0) end
if 2 * width >= w / o.leaves or width >= h / 2 then error("'frame' is too wide for this size", 0) end
if o.leaves ~= 1 and o.leaves ~= 2 then error("'leaves' must be 1 or 2", 0) end
local columns, rows = o.panels[1], o.panels[2]
if columns < 1 or rows < 1 or columns > 20 or rows > 20 then error("'panels' must be from 1 to 20", 0) end

local place
if o.wall then
  local _
  _, place = o.wall:opening(o.size, {at = o.at, form = o.form, rise = o.rise})
end
local function outline(grow)
  return archway(o.size, {form = o.form, rise = o.rise, grow = grow})
end
local function plate(name, line, from, to, holes)
  local object = sweep(name, line, {{0, 0, from}, {0, 0, to}}, {holes = holes})
  object:faces():untag()
  return object
end
-- The part of an outline where x * nx + y * ny is at least the limit
local function clip(line, nx, ny, limit)
  local result = {}
  for i, a in line do
    local b = line[i % #line + 1]
    local da, db = a[1] * nx + a[2] * ny - limit, b[1] * nx + b[2] * ny - limit
    if da >= 0 then table.insert(result, a) end
    if (da > 0 and db < 0) or (da < 0 and db > 0) then
      local t = da / (da - db)
      table.insert(result, {a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t})
    end
  end
  return result
end
local function area(line)
  local sum = 0
  for i, a in line do
    local b = line[i % #line + 1]
    sum += a[1] * b[2] - b[1] * a[2]
  end
  return math.abs(sum) / 2
end
-- A smaller outline at the same distance everywhere. All outlines run counter-clockwise
local function shrink(line, by)
  local result = line
  for i, a in line do
    local b = line[i % #line + 1]
    local x, y = b[1] - a[1], b[2] - a[2]
    local length = math.sqrt(x * x + y * y)
    if length > 1e-9 then
      local nx, ny = -y / length, x / length
      result = clip(result, nx, ny, a[1] * nx + a[2] * ny + by)
    end
  end
  return result
end

local inset = o.inset or if place then place.depth - deep else 0
-- Frame and casing are open at the bottom
local function around(grow, hole)
  local line, inner = outline(grow), outline(hole)
  line[1][2], line[#line][2], inner[1][2], inner[#inner][2] = 0, 0, 0, 0
  for i = #inner, 1, -1 do table.insert(line, inner[i]) end
  return line
end
local door = plate(o.name, around(0, -width), -inset - deep, -inset)
door:faces():tag("frame")
if o.trim > 0 then
  local casing = math.min(0.02, deep / 2)
  local sides = {{0, casing}}
  if place then table.insert(sides, {-place.depth - casing, -place.depth}) end
  for _, side in sides do
    door:join(plate(o.name .. "~trim", around(o.trim, 0), side[1], side[2])):tag("trim")
  end
end

local function bounds(line)
  local low, high = {math.huge, math.huge}, {-math.huge, -math.huge}
  for _, p in line do
    for axis = 1, 2 do
      low[axis], high[axis] = math.min(low[axis], p[axis]), math.max(high[axis], p[axis])
    end
  end
  return low, high
end

-- A leaf reaches from a height of 0 to its thickness, and its hinge is at x = 0
local function make_leaf(name, line, free)
  local low, high = bounds(line)
  local leaf_w, leaf_h = high[1] - low[1], high[2] - low[2]
  local leaf
  if o.style == "plain" then
    leaf = plate(name, line, 0, thick)
    leaf:faces():tag("leaf")
  elseif o.style == "planks" then
    local count = math.max(2, math.round(leaf_w / 0.14))
    for i = 1, count do
      local from = low[1] + leaf_w * (i - 1) / count
      local plank = clip(clip(line, 1, 0, from), -1, 0, -from - leaf_w / count)
      local part = plate(if i == 1 then name else `{name}~plank`, plank, 0, thick)
      part:faces({normal = {0, 0, 1}, within = 1}):outline():bevel(math.min(0.005, thick / 4))
      part:faces():untag():tag("leaf")
      if leaf then leaf:join(part) else leaf = part end
    end
    for _, y in {0.18, 0.78} do
      local ledge = box(`{name}~ledge`, {
        leaf_w - 0.06, 0.12, 0.025,
        at = {(low[1] + high[1]) / 2, low[2] + y * leaf_h, -0.0125},
      })
      ledge:faces():untag()
      leaf:join(ledge):tag("ledge")
    end
  else
    -- Stiles and rails around the fields, which are plates of wood or glass
    local stile = math.min(0.11, leaf_w / 5)
    local rail = if o.style == "glass" then stile / 3 else stile
    local inner = shrink(line, stile)
    local from, to = bounds(inner)
    local field_w = (to[1] - from[1] - (columns - 1) * rail) / columns
    local field_h = (to[2] - from[2] - (rows - 1) * rail) / rows
    if field_w <= 0.01 or field_h <= 0.01 then error("there is no space for so many panels", 0) end
    local fields = {}
    for column = 1, columns do
      local x = from[1] + (column - 1) * (field_w + rail)
      local strip = clip(clip(inner, 1, 0, x), -1, 0, -x - field_w)
      for row = 1, rows do
        local y = from[2] + (row - 1) * (field_h + rail)
        local field = clip(clip(strip, 0, 1, y), 0, -1, -y - field_h)
        if #field > 2 and area(field) > 0.02 * field_w * field_h then table.insert(fields, field) end
      end
    end
    leaf = plate(name, line, 0, thick, fields)
    leaf:faces():tag("leaf")
    local is_glass = o.style == "glass"
    for _, field in fields do
      local half = if is_glass then 0.003 else 0.2 * thick
      local panel = plate(`{name}~panel`, field, thick / 2 - half, thick / 2 + half)
      if not is_glass and #field == 4 then
        -- The middle is raised
        local margin, step = math.min(field_w, field_h) / 7, 0.15 * thick
        for _, z in {1, -1} do
          panel:faces({normal = {0, 0, z}, within = 1}):inset(margin):inset(step, {depth = step})
        end
        panel:faces():untag()
      end
      leaf:join(panel):tag(if is_glass then "glass" else "panel")
    end
  end

  if o.handle ~= "none" then
    local r = math.min(0.009, leaf_w / 40)
    local x = (if free > 0 then high[1] else low[1]) - free * math.min(0.06, leaf_w / 8)
    local y = math.min(1.05, low[2] + 0.5 * leaf_h)
    for _, side in {1, -1} do
      local z = if side > 0 then thick else 0
      local rose = cylinder(`{name}~rose`, {
        r = 2.8 * r, h = 0.9 * r, seg = 24, at = {x, y, z + side * 0.45 * r}, rot = {90, 0, 0},
      })
      local grip
      if o.handle == "lever" then
        local path = {{x, y, z}, {x, y, z + side * 5.5 * r}, {x - free * 13 * r, y, z + side * 5.5 * r}}
        grip = pipe(`{name}~grip`, path, {r = r, seg = 12, bend = 1.6 * r, steps = 4})
      else
        grip = lathe(`{name}~grip`, fillet({
          {0, 0}, {1.1 * r, 0}, {1.1 * r, 3 * r}, {3 * r, 4 * r}, {3 * r, 6 * r}, {0, 7 * r},
        }, {0, 0, r, r, r, 0}, {closed = false}), {seg = 24, at = {x, y, z}, rot = {90 * side, 0, 0}})
      end
      rose:join(grip)
      rose:faces():untag()
      leaf:join(rose):tag("handle")
    end
  end
  return leaf
end

-- A narrow gap between leaf and frame, also at the floor
local gap = 0.003
local line = outline(-width - gap)
line[1][2], line[#line][2] = 2 * gap, 2 * gap
local low, high = bounds(line)
for i = 1, o.leaves do
  -- Seen from outside. The side with the hinge is x = 0
  local is_left = if o.leaves == 2 then i == 1 else o.hinge == "left"
  local hinge = if is_left then low[1] else high[1]
  local part = line
  if o.leaves == 2 then
    part = if is_left then clip(line, -1, 0, gap / 2) else clip(line, 1, 0, gap / 2)
  end
  local moved = {}
  for k, p in part do moved[k] = {p[1] - hinge, p[2]} end
  local name = if o.leaves == 2 then `{o.name}_leaf{i}` else `{o.name}_leaf`
  local leaf = make_leaf(name, moved, if is_left then 1 else -1)
  local turn = if is_left then o.open else -o.open
  leaf:position({hinge, 0, -inset - deep}):rotation({0, turn, 0}):parent(door)
end
if place then
  door:rotation(place.rot):position(place.at):parent(o.wall)
  o.placed = true
end
return door
