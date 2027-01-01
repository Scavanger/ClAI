-- A plate that is laid down. Its top is at the height of the points
local o = ...
if o.h <= 0 then error("'h' must be larger than zero", 0) end
if #o.points < 3 then error("'points' needs at least three points", 0) end
local y = o.points[1][2]
local function outline(points)
  local line = {}
  for i, p in points do
    if math.abs(p[2] - y) > 1e-6 then error("all points must have the same height", 0) end
    line[i] = {p[1], -p[3]}
  end
  return line
end
local holes
if o.holes then
  holes = {}
  for i, hole in o.holes do holes[i] = outline(hole) end
end
local floor = shape(o.name, outline(o.points), {depth = o.h, holes = holes, rot = {-90, 0, 0}})
floor:apply():verts():move({0, y - o.h / 2, 0})
floor:faces("front"):untag("front"):tag("top")
floor:faces("back"):untag("back"):tag("bottom")
return floor
