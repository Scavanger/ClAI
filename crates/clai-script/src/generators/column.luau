-- Base, shaft and capital are turned around the axis. With four segments, they become square
local o = ...
local h, r, flutes = o.h, o.r, o.flutes
if h <= 0 or r <= 0 then error("'h' and 'r' must be larger than zero", 0) end
local r2 = o.r2 or if o.square then r else 0.85 * r
if r2 <= 0 or r2 > 2 * r then error("'r2' must be larger than 0 and at most twice as large as 'r'", 0) end
if flutes ~= 0 and (flutes < 6 or flutes > 64) then error("'flutes' must be 0 or from 6 to 64", 0) end
if flutes > 0 and o.square then error("use either 'flutes' or 'square'", 0) end
local base_h = if o.base then 0.9 * r else 0
local top_h = if o.capital then 0.9 * r2 else 0
if base_h + top_h > 0.6 * h then error("'r' is too large for this height", 0) end

local column
local function add(part, tag)
  part:faces():untag():tag(tag)
  if column then column:join(part) else column = part end
end
local function name() return if column then o.name .. "~part" else o.name end
local function turned(line)
  if not o.square then return lathe(name(), line, {seg = o.seg}) end
  -- The sides of a square are closer to the middle than its corners
  for _, p in line do p[1] *= math.sqrt(2) end
  return lathe(name(), line, {seg = 4, rot = {0, 45, 0}}):apply():shade(30)
end
-- A bulge between two heights, as points from the bottom to the top
local function bulge(line, x, from, to)
  local radius = (to - from) / 2
  for i = 0, 6 do
    local angle = math.pi * (i / 6 - 0.5)
    table.insert(line, {x + radius * math.cos(angle), (from + to) / 2 + radius * math.sin(angle)})
  end
end

if o.base then
  add(box(name(), {2.8 * r, 0.3 * r, 2.8 * r, anchor = "bottom"}), "base")
  local line = {{0, 0.3 * r}}
  bulge(line, 1.2 * r, 0.3 * r, 0.6 * r)
  table.insert(line, {1.12 * r, 0.66 * r})
  bulge(line, 1.06 * r, 0.7 * r, base_h)
  table.insert(line, {0, base_h})
  add(turned(line), "base")
end
if flutes > 0 then
  -- Hollows between narrow ridges, smaller towards the top
  local sections = {}
  local steps = 5
  for i = 0, 4 do
    -- A little thicker in the middle than a straight line from end to end
    local s = i / 4
    local radius = r + (r2 - r) * (s * s * 0.5 + s * 0.5)
    local line = {}
    for k = 0, flutes * steps - 1 do
      local part = k % steps / steps
      local deep = if part == 0 then 0 else math.sin(math.pi * (part - 0.1) / 0.8) * 0.09 * radius
      local angle = 2 * math.pi * k / (flutes * steps)
      table.insert(line, {(radius - deep) * math.sin(angle), (radius - deep) * math.cos(angle)})
    end
    table.insert(sections, {line, at = {0, base_h + (h - top_h - base_h) * s, 0}, rot = {-90, 0, 0}})
  end
  add(loft(name(), sections), "shaft")
else
  local line = {{0, base_h}}
  for i = 0, 6 do
    local s = i / 6
    table.insert(line, {r + (r2 - r) * (s * s * 0.5 + s * 0.5), base_h + (h - top_h - base_h) * s})
  end
  table.insert(line, {0, h - top_h})
  add(turned(line), "shaft")
end
if o.capital then
  local from = h - top_h
  local line = {{0, from}}
  bulge(line, 1.03 * r2, from, from + 0.16 * r2)
  table.insert(line, {1.02 * r2, from + 0.2 * r2})
  for i = 1, 5 do
    local angle = math.pi / 2 * i / 5
    table.insert(line, {(1.02 + 0.33 * math.sin(angle)) * r2, from + (0.58 - 0.38 * math.cos(angle)) * r2})
  end
  table.insert(line, {0, from + 0.58 * r2})
  add(turned(line), "capital")
  add(box(name(), {2.8 * r2, 0.32 * r2, 2.8 * r2, at = {0, h - 0.16 * r2, 0}}), "capital")
end
return column:pivot({0, 0, 0})
