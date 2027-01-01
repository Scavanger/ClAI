-- The feet stand on a height of 0, and the grip runs along X
local o = ...
local w, h, r = o.w, o.h, o.r
if w <= 0 or h <= 0 or r <= 0 then error("'w', 'h' and 'r' must be larger than zero", 0) end
if w < 4 * r or h < 2 * r then error("'r' is too large for this size", 0) end
local bend = o.bend or math.min(w / 4, h / 2)
-- The bar starts inside of the feet
local low = if o.foot > 0 then 0.3 * r else 0
local path = {{-w / 2, low, 0}, {-w / 2, h, 0}, {w / 2, h, 0}, {w / 2, low, 0}}
local handle
if o.flat then
  handle = sweep(o.name, rect({2.4 * r, 1.2 * r}, {r = 0.3 * r, steps = 2}), path, {bend = bend})
else
  handle = pipe(o.name, path, {r = r, bend = bend, seg = o.seg})
end
-- Few segments shall still look round, but not the bevels of the feet
if not o.flat then handle:shade(math.clamp(360 / o.seg + 10, 30, 90)) end
handle:faces("side"):untag("side"):tag("grip")
handle:faces("start | end"):untag("start"):untag("end"):tag("bottom")
if o.foot > 0 then
  if o.foot < 1.3 * r then error("'foot' must be at least 1.3 times as large as 'r'", 0) end
  local feet = {}
  for i, x in {-w / 2, w / 2} do
    local foot = cylinder(`{o.name}~foot{i}`, {r = o.foot, h = 0.8 * r, seg = 24, at = {x, 0, 0}, anchor = "bottom"})
    foot:faces("top"):outline():bevel(0.2 * r)
    for tag in foot:tags().faces do
      if tag ~= "bottom" then foot:faces(tag):untag(tag) end
    end
    foot:faces("!bottom"):tag("foot")
    feet[i] = foot
  end
  handle:union(feet)
end
return handle
