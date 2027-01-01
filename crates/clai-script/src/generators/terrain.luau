-- A grid of heights from several layers of noise, each finer and flatter than the one before
local o = ...
local w, d, h = o.size[1], o.size[2], o.h
if w <= 0 or d <= 0 then error("the size must be larger than zero", 0) end
if h < 0 or o.base < 0 then error("'h' and 'base' must not be negative", 0) end
if o.rough < 0 or o.rough > 1 then error("'rough' must be from 0 to 1", 0) end
local longer = math.max(w, d)
local every = o.every or longer / 3
if every <= 0 then error("'every' must be larger than zero", 0) end
local seg = o.seg or {math.max(1, math.round(64 * w / longer)), math.max(1, math.round(64 * d / longer))}
local nx, nz = seg[1], seg[2]
if nx < 1 or nz < 1 or nx > 512 or nz > 512 then error("'seg' must be from 1 to 512", 0) end

local cell = math.max(w / nx, d / nz)
local layers = {}
local size, share = every, 1
for i = 1, 8 do
  -- Hills that are smaller than two cells would only be jagged
  if i > 1 and size < 2 * cell then break end
  -- Each layer is turned, because the noise is 0 along the lines of a grid
  local angle = 0.6 + 1.1 * i
  layers[i] = {
    c = math.cos(angle) / size, s = math.sin(angle) / size, share = share,
    x = (o.seed * 37.719 + i * 17.31) % 251, y = (o.seed * 11.317 + i * 5.77) % 241,
    z = (o.seed * 0.7531 + i * 3.377) % 239,
  }
  size /= 2
  share *= o.rough
end
local function natural(x, z)
  local sum, weight = 0, 1
  for _, layer in layers do
    local n = math.noise(
      x * layer.c - z * layer.s + layer.x, x * layer.s + z * layer.c + layer.y, layer.z
    )
    if o.kind == "mountains" then
      -- Ridges where the noise is 0, a little rounded. Valleys have fewer small ones
      local ridge = math.max(0, 1 - 1.8 * math.sqrt(n * n + 0.0008))
      n = ridge * weight + 0.5 * n
      weight = math.clamp(1.4 * ridge, 0.1, 1)
    end
    sum += n * layer.share
  end
  return sum
end

local heights, low, high = {}, math.huge, -math.huge
for k = 0, nz do
  for i = 0, nx do
    local x, z = (i / nx - 0.5) * w, (k / nz - 0.5) * d
    local y
    if o.form then
      y = o.form(x, z)
      if type(y) ~= "number" or y ~= y or math.abs(y) == math.huge then
        error(`'form' must return a number, got {y} for {x}, {z}`, 0)
      end
    else
      y = natural(x, z)
    end
    low, high = math.min(low, y), math.max(high, y)
    table.insert(heights, y)
  end
end
if not o.form then
  -- The position is on the ground in the middle
  local scale = if high > low then h / (high - low) else 0
  local a, b = nx // 2, nz // 2
  local middle = heights[b * (nx + 1) + a + 1]
  for i, y in heights do heights[i] = (y - middle) * scale end
  low = (low - middle) * scale
end

local verts, faces = {}, {}
for k = 0, nz do
  for i = 0, nx do
    table.insert(verts, {(i / nx - 0.5) * w, heights[#verts + 1], (k / nz - 0.5) * d})
  end
end
local function at(i, k) return k * (nx + 1) + i + 1 end
for k = 0, nz - 1 do
  for i = 0, nx - 1 do
    table.insert(faces, {at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k)})
  end
end
local top = #faces
if o.base > 0 then
  -- Once around, with the ground to the left
  local rim = {}
  for i = 0, nx - 1 do table.insert(rim, at(i, nz)) end
  for k = nz, 1, -1 do table.insert(rim, at(nx, k)) end
  for i = nx, 1, -1 do table.insert(rim, at(i, 0)) end
  for k = 0, nz - 1 do table.insert(rim, at(0, k)) end
  local bottom, below = {}, {}
  for i, v in rim do
    table.insert(verts, {verts[v][1], low - o.base, verts[v][3]})
    below[i] = #verts
  end
  for i, v in rim do
    local after = i % #rim + 1
    table.insert(faces, {v, below[i], below[after], rim[after]})
    bottom[#rim + 1 - i] = below[i]
  end
  table.insert(faces, bottom)
end
local terrain = mesh(o.name, {verts = verts, faces = faces})
if o.base > 0 then
  terrain:faces():where(function(_, i) return i <= top end):tag("top")
  terrain:faces():where(function(_, i) return i > top and i < #faces end):tag("side")
  terrain:faces():where(function(_, i) return i == #faces end):tag("bottom")
else
  terrain:faces():tag("top")
end
return terrain:shade(60)
