-- A grid of points: columns around the axis, rows along the groove, which rises by one pitch on
-- each turn. Rows that leave the rod end at its ends.
local o = ...
local r, h, seg = o.r, o.h, o.seg
local pitch = o.pitch or 0.3 * r
if r <= 0 or h <= 0 or pitch <= 0 then error("'r', 'h' and 'pitch' must be larger than zero", 0) end
if seg < 6 then error("'seg' must be at least 6", 0) end
local depth = 0.6 * pitch
if depth > 0.7 * r then error("'pitch' is too large for this radius", 0) end
local core = r - depth
local turns = math.ceil(h / pitch)
if turns * seg > 50000 then error("there are too many turns, use a larger 'pitch'", 0) end

-- One turn of the profile: {height in turns, radius}
local profile = {{0, core}, {0.25, core}, {0.5625, r}, {0.6875, r}}
local verts, rows = {}, 4 * (turns + 3)
local function add(column, y, radius)
  local angle = 2 * math.pi * column / seg
  table.insert(verts, {radius * math.sin(angle), y - h / 2, radius * math.cos(angle)})
  return #verts
end

local grid = {}
for column = 0, seg - 1 do
  local low, high = add(column, 0, core), add(column, h, core)
  local points = {}
  for row = 1, rows do
    local knot = profile[(row - 1) % 4 + 1]
    local y = pitch * ((row - 1) // 4 - 1 + knot[1] + column / seg)
    if y < 0.01 * pitch then
      points[row] = low
    elseif y > h - 0.01 * pitch then
      points[row] = high
    else
      -- Both ends are beveled as far as the groove is deep
      points[row] = add(column, y, math.min(knot[2], core + y, core + h - y))
    end
  end
  points.low, points.high = low, high
  grid[column + 1] = points
end

local faces, bottom, top = {}, {}, {}
for column, left in grid do
  -- After a full turn, the same groove is one pitch higher
  local right, rise = grid[column + 1], 0
  if not right then right, rise = grid[1], 4 end
  for row = 1, rows - 1 - rise do
    local face = {}
    for _, vert in {left[row], right[row + rise], right[row + rise + 1], left[row + 1]} do
      if vert ~= face[#face] and vert ~= face[1] then table.insert(face, vert) end
    end
    if #face > 2 then table.insert(faces, face) end
  end
  table.insert(bottom, 1, left.low)
  table.insert(top, left.high)
end
table.insert(faces, bottom)
table.insert(faces, top)

local rod = mesh(o.name, {verts = verts, faces = faces})
rod:faces({normal = {0, 1, 0}, within = 1}):tag("top")
rod:faces({normal = {0, -1, 0}, within = 1}):tag("bottom")
rod:faces("!*"):tag("thread")
if o.anchor ~= "center" then
  rod:verts():move({0, o.anchor == "bottom" and h / 2 or -h / 2, 0})
end
return rod
