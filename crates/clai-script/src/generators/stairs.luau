-- The object is at the front of the lowest step, in the middle, and the stairs lead to -Z
local o = ...
local h, w, going = o.h, o.w, o.going
if h <= 0 or w <= 0 or going <= 0 then error("'h', 'w' and 'going' must be larger than zero", 0) end
local count = o.steps or math.max(2, math.round(h / 0.175))
if count < 2 or count > 500 then error("'steps' must be from 2 to 500", 0) end
local turn = math.abs(o.turn)
if turn ~= 0 and turn ~= 90 and turn ~= 180 then error("'turn' must be 0, 90, 180, -90 or -180", 0) end
if turn ~= 0 and count < 4 then error("stairs that turn need at least 4 steps", 0) end
local to_left = if o.turn < 0 then -1 else 1
local rise = h / count
-- How far the underside is below the steps, straight down
local under = math.min(0.15, 1.2 * rise) * math.sqrt(1 + (rise / going) ^ 2)
local board = 0.04

local result
local function add(part)
  if result then result:join(part) else result = part end
end
local function name() return if result then o.name .. "~part" else o.name end

-- Where a point beside or ahead of a place is, with the height above it
local function beside(place, x, y, ahead)
  local angle = math.rad(place.turn)
  local sin, cos = math.sin(angle), math.cos(angle)
  return place.at + vec(x * cos - ahead * sin, y, -x * sin - ahead * cos)
end

-- The parts of a flight are built where the first one is, and then moved
local function put(part, place)
  local p = part:position()
  part:rotation({0, place.turn, 0}):position(beside(place, p.x, p.y, -p.z))
  add(part)
end
-- Moves a silhouette of {distance, height} sideways, from one side to the other
local function body(line, from, to)
  return sweep(name(), line, {{from, 0, 0}, {to, 0, 0}})
end
local function name_faces(part)
  local tops = part:faces({normal = {0, 1, 0}, within = 5})
  local fronts = part:faces({normal = {0, 0, 1}, within = 5})
  local sides = part:faces("start | end")
  part:faces():untag()
  tops:tag("tread")
  fronts:tag("riser")
  sides:tag("side")
  part:faces("!tread & !riser & !side"):tag("bottom")
  return part
end
local function clip(line, axis, limit, sign)
  local clipped = {}
  for i, a in line do
    local b = line[i % #line + 1]
    local da, db = (a[axis] - limit) * sign, (b[axis] - limit) * sign
    if da >= 0 then table.insert(clipped, a) end
    if (da > 0 and db < 0) or (da < 0 and db > 0) then
      local t = da / (da - db)
      table.insert(clipped, {a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t})
    end
  end
  return clipped
end

-- Steps from a floor or landing upwards, the last of them below the next one
local function flight(steps, place)
  local length, base = steps * going, -place.at.y
  if o.kind == "open" then
    local slope = rise / going
    for i = 1, steps do
      local tread = box(name(), {
        w - 2 * board, board, going + 0.02,
        at = {0, i * rise - board / 2, -(i - 0.5) * going + 0.01},
      })
      tread:faces():untag()
      tread:faces({normal = {0, 1, 0}}):tag("tread")
      tread:faces("!tread"):tag("side")
      put(tread, place)
    end
    -- Boards on both sides that the treads are fixed to
    local line = {
      {-length, rise * 0.8 - slope * length}, {2 * length, rise * 0.8 + slope * 2 * length},
      {2 * length, 2 * slope * length - under}, {-length, -slope * length - under},
    }
    line = clip(clip(line, 1, 0, 1), 1, length + board / 2, -1)
    line = clip(line, 2, if base < 0 then -under else 0, 1)
    for _, side in {-1, 1} do
      local from = side * (w / 2 - board / 2) - board / 2
      local stringer = body(line, from, from + board)
      stringer:faces():untag():tag("stringer")
      put(stringer, place)
    end
    return
  end
  local line = {{0, 0}}
  for i = 1, steps do
    table.insert(line, {(i - 1) * going, i * rise})
    table.insert(line, {i * going, i * rise})
  end
  local slant = steps * rise - under
  if o.kind == "solid" or (base == 0 and under * going / rise > length - 0.01) then
    table.insert(line, {length, base})
    if base < 0 then table.insert(line, {0, base}) end
  else
    table.insert(line, {length, slant})
    table.insert(line, if base < 0 then {0, -under} else {under * going / rise, 0})
  end
  put(name_faces(body(line, -w / 2, w / 2)), place)
end

local first = {at = vec(0, 0, 0), turn = 0}
local margin = 0.05
local rails = {}
if turn == 0 then
  local steps = count - 1
  flight(steps, first)
  for _, side in {-1, 1} do
    local x = side * (w / 2 - margin)
    rails[side] = {
      beside(first, x, rise, going / 2), beside(first, x, steps * rise, (steps - 0.5) * going),
    }
  end
else
  -- The landing is a step as well
  local below = count // 2
  local above = count - below - 1
  local level, length = below * rise, (below - 1) * going
  flight(below - 1, first)
  local gap = if turn == 180 then 0.1 else 0
  local width = if turn == 180 then 2 * w + gap else w
  local middle = -to_left * (width - w) / 2
  local thick = if o.kind == "solid" then level elseif o.kind == "slab" then under else board
  local landing = box(name(), {width, thick, w, at = {middle, level - thick / 2, -length - w / 2}})
  landing:faces():untag("left"):untag("right"):untag("back")
  landing:faces("top"):untag():tag("tread"):tag("landing")
  landing:faces("front"):untag():tag("riser")
  add(landing)
  if o.kind == "open" then
    for _, x in {middle - width / 2 + margin, middle + width / 2 - margin} do
      for _, z in {-length - margin, -length - w + margin} do
        local post = box(name(), {0.08, level - board, 0.08, at = {x, 0, z}, anchor = "bottom"})
        post:faces():untag():tag("stringer")
        add(post)
      end
    end
  end
  local second = if turn == 90
    then {at = vec(-to_left * w / 2, level, -length - w / 2), turn = 90 * to_left}
    else {at = vec(-to_left * (w + gap), level, -length), turn = 180}
  flight(above, second)

  -- The inner line goes around a corner at the landing, the outer one around the landing
  for _, side in {-1, 1} do
    local x = side * (w / 2 - margin)
    local is_inner = side == -to_left
    local path = {
      beside(first, x, rise, going / 2), beside(first, x, (below - 1) * rise, length - going / 2),
    }
    local far = length + w - margin
    if is_inner then
      table.insert(path, beside(first, x, level, length + margin))
      if turn == 180 then table.insert(path, beside(second, x, 0, -margin)) end
    else
      table.insert(path, beside(first, x, level, length + margin))
      table.insert(path, beside(first, x, level, far))
      if turn == 180 then table.insert(path, beside(second, x, 0, margin - w)) end
      table.insert(path, beside(second, x, 0, -margin))
    end
    table.insert(path, beside(second, x, rise, going / 2))
    table.insert(path, beside(second, x, above * rise, (above - 0.5) * going))
    rails[side] = path
  end
end
for side, path in rails do
  if o.railing == "both" or o.railing == (if side < 0 then "left" else "right") then
    result:join(railing(o.name .. "~rail", path, {style = o.style}))
  end
end
return result:pivot({0, 0, 0})
