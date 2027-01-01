-- The line starts at the bottom right and goes over the top to the bottom left
local o = ...
local a, h, grow, steps = o.size[1] / 2, o.size[2], o.grow, o.steps
if a <= 0 or h <= 0 then error("the size must be larger than zero", 0) end
if a + grow <= 0 or h + 2 * grow <= 0 then error("'grow' leaves nothing", 0) end
if steps < 1 or steps > 100 then error("'steps' must be from 1 to 100", 0) end
if o.form == "circle" then
  local line = {}
  for i = 0, 4 * steps - 1 do
    local angle = math.pi / 2 * (i / steps - 1)
    table.insert(line, {(a + grow) * math.cos(angle), h / 2 + (h / 2 + grow) * math.sin(angle)})
  end
  return line
end

-- An arch that starts at the bottom has no straight sides
local side, low = a + grow, -grow
if o.rise and o.rise > h then error("'rise' must not be larger than the height", 0) end
local line = {}
local function add(x, y) table.insert(line, {x, y}) end
if o.form == "flat" then
  add(side, low)
  add(side, h + grow)
  add(-side, h + grow)
  add(-side, low)
elseif o.form == "arch" then
  -- One circle through both ends of the arch and its top
  local rise = o.rise or math.min(a, h)
  if rise <= 0 or rise > a * 1.0001 then
    error("'rise' must be larger than 0 and at most half the width, higher arches are pointed", 0)
  end
  local r = (a * a + rise * rise) / (2 * rise)
  local middle = h - r
  r += grow
  local half = math.asin(math.min(side / r, 1))
  local has_sides = middle + r * math.cos(half) > low + 1e-9
  if has_sides then add(side, low) else half = math.acos(math.clamp((low - middle) / r, -1, 1)) end
  local count = math.max(2, math.ceil(4 * steps * half / math.pi))
  for i = 0, count do
    local angle = half * (1 - 2 * i / count)
    add(r * math.sin(angle), middle + r * math.cos(angle))
  end
  if has_sides then add(-side, low) end
else
  -- Two circles, each with its middle at the height where the arch starts
  local rise = o.rise or math.min(1.5 * a, h)
  if rise < a then error("'rise' must be at least half the width for a pointed arch", 0) end
  local r = (a * a + rise * rise) / (2 * a)
  local middle, start = a - r, h - rise
  r += grow
  local has_sides = start > low + 1e-9
  local from = if has_sides then 0 else math.asin(math.clamp((low - start) / r, 0, 1))
  local to = math.acos(math.min(-middle / r, 1))
  if has_sides then add(side, low) end
  for i = 0, 2 * steps do
    local part = if i <= steps then i / steps else 2 - i / steps
    local angle = from + (to - from) * part
    local x = if i == steps then 0 else middle + r * math.cos(angle)
    add(if i < steps then x else -x, start + r * math.sin(angle))
  end
  if has_sides then add(-side, low) end
end
return line
