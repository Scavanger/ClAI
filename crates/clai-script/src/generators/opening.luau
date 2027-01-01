-- Looks for the closest upright face, measures how thick the wall is there, and cuts through it
local o, wall = ...
local w, h, at = o.size[1], o.size[2], o.at
if w <= 0 or h <= 0 then error("the size must be larger than zero", 0) end
local has_outside = wall:tags().faces.outside ~= nil
local faces
if has_outside then
  faces = wall:faces("outside")
else
  faces = wall:faces():where(function(f) return math.abs(f.normal.y) < 0.02 end)
  if #faces == 0 then error("the object has no upright faces", 0) end
end
local middle = at + vec(0, h / 2, 0)
local hit = faces:closest(middle)
local point, normal = hit.point, hit.normal
local through = wall:raycast(point - normal * 0.0001, -normal)
if not through then error("there is no other side behind this place", 0) end
local depth = math.round((through.distance + 0.0001) * 100000) / 100000
-- In the middle between two equal sides, the front or the right one is the outside
local is_middle = math.abs(hit.distance - vector.magnitude(through.point - middle)) < 0.0001
if not has_outside and is_middle and (normal.z < -0.001 or (normal.z < 0.001 and normal.x < 0)) then
  point, normal = through.point, -normal
end

local yaw = math.deg(math.atan2(normal.x, normal.z))
if yaw < -179.999 then yaw = 180 end
local place = vec(point.x, at.y, point.z)
local function outline(grow)
  return archway(o.size, {form = o.form, rise = o.rise, grow = grow})
end
-- Every point has to lie on this side of the wall, a little inside of the border
local right = vec(normal.z, 0, -normal.x)
for _, p in outline(-0.002) do
  local corner = place + right * p[1] + vec(0, p[2], 0)
  if faces:closest(corner).distance > 0.001 then
    local x, y = math.round(corner.x * 1000) / 1000, math.round(corner.y * 1000) / 1000
    local z = math.round(corner.z * 1000) / 1000
    error(`the opening reaches beyond the wall or into another opening at \{{x}, {y}, {z}}`, 0)
  end
end

local line = outline(0)
if o.form ~= "circle" and faces:closest(place - vec(0, 0.002, 0)).distance > 0.001 then
  -- It starts at the lower edge, which disappears as well
  line[1][2] -= 0.05
  line[#line][2] -= 0.05
end
local hole = shape(wall:name() .. "~opening", line, {
  depth = depth + 0.02,
  at = place - normal * (depth / 2),
  rot = {0, yaw, 0},
})
local reveal = wall:subtract(hole):untag():tag("reveal")
return reveal, {at = place, rot = vec(0, yaw, 0), depth = depth}
