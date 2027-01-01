-- The flanks of the teeth are involutes, so that two gears roll on each other
local o = ...
local r, teeth, h = o.r, o.teeth, o.h
if r <= 0 or h <= 0 then error("'r' and 'h' must be larger than zero", 0) end
if teeth < 6 or teeth > 400 then error("'teeth' must be from 6 to 400", 0) end
local module = 2 * r / teeth
local inner, outer = r - 1.25 * module, r + module
if o.bore >= inner then
  error(`'bore' must be smaller than {string.format("%.4g", inner)} here`, 0)
end

-- How far a flank turns from the circle where it starts up to a radius
local pressure = math.rad(20)
local base = r * math.cos(pressure)
local function involute(angle) return math.tan(angle) - angle end
-- The teeth are slightly narrower than the gaps
local half = math.pi / (2 * teeth) * 0.97 + involute(pressure)
local function half_angle(radius)
  return half - involute(math.acos(math.min(base / radius, 1)))
end

local flank = {}
if inner < base then table.insert(flank, {inner, half_angle(base)}) end
local steps, from = 4, math.max(inner, base)
for i = 0, steps do
  local radius = from + (outer - from) * i / steps
  table.insert(flank, {radius, math.max(half_angle(radius), 0.1 / teeth)})
end

local outline = {}
for tooth = 0, teeth - 1 do
  local middle = math.pi / 2 - 2 * math.pi * tooth / teeth
  local function add(point, side)
    local angle = middle + side * point[2]
    table.insert(outline, {point[1] * math.cos(angle), point[1] * math.sin(angle)})
  end
  for i = 1, #flank do add(flank[i], 1) end
  for i = #flank, 1, -1 do add(flank[i], -1) end
end

-- It is made upright and then laid down, so that the first tooth points to the front
local holes = if o.bore > 0 then circle(o.bore, {seg = 32}) else nil
local gear = shape(o.name, outline, {depth = h, holes = holes, rot = {90, 0, 0}}):apply()
gear:faces("front"):untag("front"):tag("bottom")
gear:faces("back"):untag("back"):tag("top")
gear:faces("side"):untag("side"):tag("teeth")
if o.anchor ~= "center" then
  gear:verts():move({0, o.anchor == "bottom" and h / 2 or -h / 2, 0})
end
return gear
