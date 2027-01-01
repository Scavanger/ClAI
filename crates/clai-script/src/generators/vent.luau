-- Each face is divided by lines at equal distances, and every second strip is pushed in
local o, faces = ...
if o.count < 1 or o.count > 200 then error("'count' must be from 1 to 200", 0) end
if o.depth <= 0 then error("'depth' must be larger than zero", 0) end
if o.bar <= 0 or o.border <= 0 then error("'bar' and 'border' must be larger than zero", 0) end

local slots
for _, face in faces:each() do
  local normal = face:normal()
  face = face:inset(o.border)
  -- The direction from slot to slot: upwards as far as the face allows it
  local up = if math.abs(normal.y) < 0.99 then vec(0, 1, 0) else vec(0, 0, -1)
  if o.upright then up = vector.cross(up, normal) end
  up = vector.normalize(up - normal * vector.dot(up, normal))
  local low, high = math.huge, -math.huge
  for _, vert in face:verts():each() do
    local height = vector.dot(vert:center(), up)
    low, high = math.min(low, height), math.max(high, height)
  end
  local slot = (high - low) / (o.count + (o.count - 1) * o.bar)
  local step = slot * (1 + o.bar)

  local middle = face:center()
  middle -= up * vector.dot(middle, up)
  face:tag("vent.new")
  local function strips() return face:connected():faces("vent.new") end
  for i = 1, o.count - 1 do
    for _, height in {low + step * i - slot * o.bar, low + step * i} do
      strips():cut(middle + up * height, up)
    end
  end
  local function is_slot(f)
    return (vector.dot(f.center, up) - low) % step < slot
  end
  local floors = strips():where(is_slot)
  strips():untag("vent.new")
  floors = floors:extrude(-o.depth)
  if o.slanted then
    -- The lower edge of each floor returns to the surface and is joined with the edge there
    for _, floor in floors:each() do
      local center = vector.dot(floor:center(), up)
      local edge = floor:verts():where(function(v) return vector.dot(v.center, up) < center end)
      edge:move(normal * o.depth):grow():merge(o.depth / 1000)
    end
    floors:shade("hard")
  end
  slots = if slots then slots + floors else floors
end
return slots:tag("vent")
