-- Steps like pieces of a cake around a pole. The lowest one starts at the front
local o = ...
local h, r, pole = o.h, o.r, o.pole
if h <= 0 or pole <= 0 then error("'h' and 'pole' must be larger than zero", 0) end
if r < 3 * pole then error("'r' must be at least 3 times as large as 'pole'", 0) end
local count = o.steps or math.max(3, math.round(h / 0.19))
if count < 3 or count > 500 then error("'steps' must be from 3 to 500", 0) end
-- The last step is the floor that the stairs lead to
local rise, angle = h / count, math.rad(o.turn) / (count - 1)
if math.abs(angle) < 0.02 or math.abs(angle) > 1.6 then
  error("'turn' gives steps that are too narrow or too wide", 0)
end
local thick = math.min(0.05, rise / 3)
local result = cylinder(o.name, {r = pole, h = h + 0.9, seg = 24, anchor = "bottom"})
result:faces():untag():tag("pole")

-- Counter-clockwise from above is a positive turn around Y, starting at the front
local function at(radius, a, y) return {radius * math.sin(a), y, radius * math.cos(a)} end
local function add(part, tag)
  part:faces():untag():tag(tag)
  result:join(part)
end
for i = 1, count - 1 do
  -- A little wider than its part of the circle, so that the steps overlap
  local from, to = (i - 1) * angle, (i + 0.15) * angle
  local line, parts = {{0, 0}}, math.max(2, math.ceil(math.abs(to - from) / 0.1))
  for k = 0, parts do
    local a = from + (to - from) * k / parts
    table.insert(line, {r * math.sin(a), -r * math.cos(a)})
  end
  local step = shape(o.name .. "~step", line, {
    depth = thick, at = {0, i * rise - thick / 2, 0}, rot = {-90, 0, 0},
  })
  local top = step:faces("front")
  step:faces():untag()
  top:tag("tread")
  step:faces("!tread"):tag("side")
  result:join(step)
end
if o.railing then
  local rail, edge = {}, r - 0.04
  for i = 1, count - 1 do
    local a, y = (i - 0.5) * angle, i * rise
    add(cylinder(o.name .. "~bar", {
      r = 0.01, h = 0.9, seg = 8, at = at(edge, a, y - thick / 2), anchor = "bottom",
    }), "bar")
    table.insert(rail, at(edge, a, y + 0.9))
  end
  add(pipe(o.name .. "~rail", rail, {r = 0.02, seg = 12, smooth = true, steps = 4}), "rail")
end
return result
