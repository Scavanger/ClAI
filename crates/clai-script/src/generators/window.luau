-- The object is at the bottom middle on the outside of the wall, and the window lies behind it
local o = ...
local w, h, deep, width = o.size[1], o.size[2], o.depth, o.frame
if w <= 0 or h <= 0 or deep <= 0 or width <= 0 then
  error("the size, 'frame' and 'depth' must be larger than zero", 0)
end
if 2 * width >= math.min(w, h) then error("'frame' is too wide for this size", 0) end
local columns, rows = o.panes[1], o.panes[2]
if columns < 1 or rows < 1 or columns > 50 or rows > 50 then error("'panes' must be from 1 to 50", 0) end

local place
if o.wall then
  local _
  _, place = o.wall:opening(o.size, {at = o.at, form = o.form, rise = o.rise})
end
local function outline(grow)
  return archway(o.size, {form = o.form, rise = o.rise, grow = grow})
end
-- A plate between two distances from the wall
local function plate(name, line, from, to, holes)
  local object = sweep(`{o.name}{name}`, line, {{0, 0, from}, {0, 0, to}}, {holes = holes})
  object:faces():untag()
  return object
end
-- The part of an outline on one side of a line
local function clip(line, axis, limit, sign)
  local result = {}
  for i, a in line do
    local b = line[i % #line + 1]
    local da, db = (a[axis] - limit) * sign, (b[axis] - limit) * sign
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

local inset = o.inset or if place then (place.depth - deep) / 2 else 0
local inner = outline(-width)
local pane_w = (w - 2 * width - (columns - 1) * o.bar) / columns
local pane_h = (h - 2 * width - (rows - 1) * o.bar) / rows
if pane_w <= 0 or pane_h <= 0 then error("there is no space for so many panes", 0) end
local holes = {}
for column = 1, columns do
  local x = -w / 2 + width + (column - 1) * (pane_w + o.bar)
  local strip = clip(clip(inner, 1, x, 1), 1, x + pane_w, -1)
  for row = 1, rows do
    local y = width + (row - 1) * (pane_h + o.bar)
    local pane = clip(clip(strip, 2, y, 1), 2, y + pane_h, -1)
    -- Nothing but a splinter may remain next to an arch
    if #pane > 2 and area(pane) > 0.02 * pane_w * pane_h then table.insert(holes, pane) end
  end
end
local window = plate("", outline(0), -inset - deep, -inset, holes)
window:faces():tag("frame")
if o.glass then
  local thick = math.min(0.01, deep / 4)
  local middle = -inset - deep / 2
  local glass = plate("~glass", outline(-width / 2), middle - thick / 2, middle + thick / 2)
  window:join(glass):tag("glass")
end

local has_sill = o.sill > 0 and o.form ~= "circle"
if o.trim > 0 then
  local thick = math.min(0.02, deep / 2)
  local sides = {{0, thick}}
  if place then table.insert(sides, {-place.depth - thick, -place.depth}) end
  for i, side in sides do
    local casing
    if has_sill and i == 1 then
      -- Open at the bottom, where the sill is
      local line, hole = outline(o.trim), outline(0)
      line[1][2], line[#line][2] = 0, 0
      for k = #hole, 1, -1 do table.insert(line, hole[k]) end
      casing = plate("~trim", line, side[1], side[2])
    else
      casing = plate("~trim", outline(o.trim), side[1], side[2], {outline(0)})
    end
    window:join(casing):tag("trim")
  end
end
if has_sill then
  local from, to = -inset - 0.005, o.sill
  local thick = math.min(0.045, h / 10)
  local sill = box(o.name .. "~sill", {
    -- Wider than the casing, so that their sides are not in the same plane
    w + 2 * math.max(o.trim + 0.01, 0.04), thick, to - from,
    at = {0, 0.01 - thick / 2, (from + to) / 2},
  })
  sill:faces():untag()
  window:join(sill):tag("sill")
end
if place then
  window:rotation(place.rot):position(place.at):parent(o.wall)
  o.placed = true
end
return window
