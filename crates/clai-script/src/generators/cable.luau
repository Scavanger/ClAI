-- Between two points, a cable hangs in a parabola, which hardly differs from the real curve
local o = ...
if #o.points < 2 then error("'points' needs at least two points", 0) end
if o.sag < 0 then error("'sag' must not be negative", 0) end
local steps = math.max(o.steps, 2)
local path = {o.points[1]}
for i = 2, #o.points do
  local from, to = o.points[i - 1], o.points[i]
  local way = to - from
  local drop = o.sag * vector.magnitude(vec(way.x, 0, way.z))
  for step = 1, steps do
    local t = step / steps
    table.insert(path, from + way * t - vec(0, 4 * drop * t * (1 - t), 0))
  end
end
return pipe(o.name, path, {r = o.r, seg = o.seg, bend = 0}):shade(80)
