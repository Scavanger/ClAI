-- A roof is described by a line from the eave to the ridge, as {distance inwards from the outside of
-- the wall, height above the wall}, once for the top and once for the underside. Gables repeat it on
-- two sides, hips on all four
local o = ...
local w, d, t = o.size[1], o.size[2], o.h
if w <= 0 or d <= 0 or t <= 0 then error("the size and 'h' must be larger than zero", 0) end
if o.pitch < 1 or o.pitch > 80 then error("'pitch' must be from 1 to 80", 0) end
if o.verge < 0 or o.gable < 0 or o.courses < 0 or (o.overhang or 0) < 0 then
  error("'overhang', 'verge', 'gable' and 'courses' must not be negative", 0)
end
local is_hip = o.kind == "hip" or o.kind == "mansard"
local is_broken = o.kind == "gambrel" or o.kind == "mansard"
local along_x = if o.ridge then o.ridge == "x" else (w >= d or o.kind == "shed")
-- Everything is built with the ridge along X
if not along_x then w, d = d, w end
local half = if is_hip then math.min(w, d) / 2 elseif o.kind == "shed" then d else d / 2
local overhang = o.overhang or if is_broken then 0.15 else 0.4

-- The underside goes through the upper edge of the wall
local upper = math.tan(math.rad(o.pitch))
local under = {}
if is_broken then
  if o.steep <= o.pitch or o.steep > 89 then
    error("'steep' must be larger than 'pitch' and at most 89", 0)
  end
  local share = o.share or if is_hip then 0.15 else 0.3
  if share <= 0 or share >= 1 then error("'share' must be between 0 and 1", 0) end
  local lower, at = math.tan(math.rad(o.steep)), share * half
  under = {{-overhang, -overhang * lower}, {at, at * lower}, {half, at * lower + (half - at) * upper}}
else
  under = {{-overhang, -overhang * upper}, {half, half * upper}}
end
-- The top is parallel to it, and both ends are upright
local lines = {}
for i = 1, #under - 1 do
  local a, b = under[i], under[i + 1]
  local slope = (b[2] - a[2]) / (b[1] - a[1])
  local length = math.sqrt(1 + slope * slope)
  lines[i] = {slope = slope, base = a[2] - slope * a[1] + t * length, nx = -slope / length, ny = 1 / length}
end
local corners = {{-overhang, lines[1].base - lines[1].slope * overhang}}
for i = 2, #lines do
  local a, b = lines[i - 1], lines[i]
  local x = (b.base - a.base) / (a.slope - b.slope)
  corners[i] = {x, a.base + a.slope * x}
end
table.insert(corners, {half, lines[#lines].base + lines[#lines].slope * half})
local top = corners
if o.courses > 0 then
  -- The lower edge of each row lies on the row below it
  top = {}
  local raised = math.min(0.1 * o.courses, 0.5 * t)
  for i, line in lines do
    local a, b = corners[i], corners[i + 1]
    local length = math.sqrt((b[1] - a[1]) ^ 2 + (b[2] - a[2]) ^ 2)
    local rows = math.max(1, math.round(length / o.courses))
    for row = 1, rows do
      local from, to = (row - 1) / rows, row / rows
      table.insert(top, {
        a[1] + (b[1] - a[1]) * from + line.nx * raised, a[2] + (b[2] - a[2]) * from + line.ny * raised,
      })
      table.insert(top, {a[1] + (b[1] - a[1]) * to, a[2] + (b[2] - a[2]) * to})
    end
  end
end

local verts, faces, names = {}, {}, {}
local function vert(x, y, z)
  table.insert(verts, {x, y, z})
  return #verts
end
local function face(name, corners)
  local clean = {}
  for i, v in corners do
    if v ~= corners[i % #corners + 1] then table.insert(clean, v) end
  end
  table.insert(faces, clean)
  table.insert(names, name)
end
if is_hip then
  -- Four corners for each point of the line. At the ridge, two or all of them are the same
  local function ring(p)
    local x, z = math.max(w / 2 - p[1], 0), math.max(d / 2 - p[1], 0)
    if x < 1e-9 and z < 1e-9 then
      local v = vert(0, p[2], 0)
      return {v, v, v, v}
    elseif z < 1e-9 then
      local a, b = vert(x, p[2], 0), vert(-x, p[2], 0)
      return {a, a, b, b}
    elseif x < 1e-9 then
      local a, b = vert(0, p[2], z), vert(0, p[2], -z)
      return {a, b, b, a}
    end
    return {vert(x, p[2], z), vert(x, p[2], -z), vert(-x, p[2], -z), vert(-x, p[2], z)}
  end
  local function connect(name, p, q)
    for i = 1, 4 do face(name, {p[i], p[i % 4 + 1], q[i % 4 + 1], q[i]}) end
  end
  local above, below = {}, {}
  for i, p in top do above[i] = ring(p) end
  for i, p in under do below[i] = ring(p) end
  for i = 1, #above - 1 do connect("roof", above[i], above[i + 1]) end
  for i = 1, #below - 1 do connect("soffit", below[i + 1], below[i]) end
  connect("eave", below[1], above[1])
else
  -- The outline of the end, from the eave at the front over the ridge to the back and below it
  local line = {}
  local function add(p, side, name)
    local z = if o.kind == "shed" then d / 2 - p[1] else side * (half - p[1])
    table.insert(line, {z, p[2], name})
  end
  for i, p in top do add(p, 1, "roof") end
  if o.kind == "shed" then
    -- Its upper end also hangs over the wall
    local more = overhang
    local a, b = line[#line], lines[#lines].slope
    a[1] -= more
    a[2] += more * b
    a[3] = "eave"
    add({half + more, under[#under][2] + more * b}, 1, "soffit")
  else
    for i = #top - 1, 1, -1 do add(top[i], -1, "roof") end
    line[#line][3] = "eave"
    for i = 1, #under do add(under[i], -1, "soffit") end
    for i = #under - 1, 2, -1 do add(under[i], 1, "soffit") end
  end
  add(under[1], 1, "eave")
  local x, count = w / 2 + o.verge, #line
  for _, side in {-x, x} do
    for _, p in line do vert(side, p[2], p[1]) end
  end
  local left, right = {}, {}
  for i, p in line do
    local after = i % count + 1
    face(p[3], {i, count + i, count + after, after})
    left[i], right[i] = i, 2 * count + 1 - i
  end
  face("verge", left)
  face("verge", right)
end
local roof = mesh(o.name, {verts = verts, faces = faces})
for _, name in {"roof", "soffit", "eave", "verge"} do
  roof:faces():where(function(_, i) return names[i] == name end):tag(name)
end
roof:shade(10)

-- Walls between the upper edge of the walls and the underside
if not is_hip and o.gable > 0 then
  if 2 * o.gable >= math.min(w, d) then error("'gable' is too thick for this size", 0) end
  local number = 0
  local function gable(line, from, to, is_first)
    number += 1
    local wall = sweep(`{o.name}_gable{number}`, line, {{from, 0, 0}, {to, 0, 0}})
    local low, high = wall:faces("start"), wall:faces("end")
    wall:faces():untag()
    if is_first then low, high = high, low end
    low:tag("outside")
    high:tag("inside")
    wall:faces("!outside & !inside", {normal = {0, -1, 0}, within = 1}):tag("bottom")
    wall:faces("!outside & !inside & !bottom"):tag("top")
    return wall
  end
  -- Along X, an outline has its first value to -Z
  local line = {}
  if o.kind == "shed" then
    line = {{-d / 2, 0}, {d / 2 - o.gable, 0}, {d / 2 - o.gable, (d - o.gable) * upper}}
  else
    table.insert(line, {-d / 2, 0})
    table.insert(line, {d / 2, 0})
    for i = 2, #under do table.insert(line, {half - under[i][1], under[i][2]}) end
    for i = #under - 1, 2, -1 do table.insert(line, {under[i][1] - half, under[i][2]}) end
  end
  gable(line, w / 2 - o.gable, w / 2, true):parent(roof)
  gable(line, -w / 2, -w / 2 + o.gable, false):parent(roof)
  if o.kind == "shed" then
    -- The wall on the high side
    local high = {
      {d / 2 - o.gable, 0}, {d / 2, 0}, {d / 2, d * upper}, {d / 2 - o.gable, (d - o.gable) * upper},
    }
    local wall = gable(high, -w / 2, w / 2, true)
    wall:faces():untag()
    wall:faces({normal = {0, 0, -1}, within = 1}):tag("outside")
    wall:faces({normal = {0, 0, 1}, within = 1}):tag("inside")
    wall:faces({normal = {0, -1, 0}, within = 1}):tag("bottom")
    wall:faces("!outside & !inside & !bottom"):tag("top")
    wall:parent(roof)
  end
end
if not along_x then
  -- The first gable comes to the front
  roof:rotate({0, -90, 0})
  roof:apply()
  for _, child in roof:children() do child:apply() end
end
return roof
