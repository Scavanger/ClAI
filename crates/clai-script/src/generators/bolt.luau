-- The underside of the head is at a height of 0, and the shaft points down
local o = ...
local r, seg = o.r, o.seg
if r <= 0 then error("'r' must be larger than zero", 0) end
if o.h < 0 then error("'h' must not be negative", 0) end

-- Gives all faces one tag instead of those they have
local function name_faces(object, name)
  for tag in object:tags().faces do object:faces(tag):untag(tag) end
  object:faces():tag(name)
end

-- Sizes of the head, and how far the hole for the tool goes down from its top
local head, top, drive
if o.head == "hex" then
  top = 1.3 * r
  head = prism(o.name, {n = 6, r = 1.85 * r, h = top, anchor = "bottom"})
  head:faces("top"):outline():bevel(0.15 * r)
elseif o.head == "socket" then
  top, drive = 2 * r, r
  head = cylinder(o.name, {r = 1.6 * r, h = top, seg = seg, anchor = "bottom"})
  head:faces("top"):outline():bevel(0.15 * r)
elseif o.head == "round" then
  top, drive = 1.1 * r, 0.6 * r
  -- An arc from the edge to the middle
  local width = 1.8 * r
  local arc = (width ^ 2 + top ^ 2) / (2 * top)
  local line = {{0, 0}}
  for i = 0, 5 do
    local angle = math.asin(width / arc) * (1 - i / 5)
    table.insert(line, {arc * math.sin(angle), arc * math.cos(angle) - arc + top})
  end
  head = lathe(o.name, line, {seg = seg})
else
  top, drive = 0, 0.6 * r
  head = lathe(o.name, {{0, -0.9 * r}, {1.02 * r, -0.9 * r}, {1.9 * r, 0}, {0, 0}}, {seg = seg})
end
name_faces(head, "head")

local low = top == 0 and -0.9 * r or 0
if o.h > -low then
  -- The shaft ends inside of the head
  local length = o.h + low + 0.4 * r
  local options = {r = r, h = length, seg = seg, at = {0, low + 0.4 * r, 0}, anchor = "top"}
  local shaft
  if o.thread then
    options.pitch = o.pitch
    shaft = thread(o.name .. "~shaft", options)
  else
    shaft = cylinder(o.name .. "~shaft", options)
    shaft:faces("bottom"):outline():bevel(0.15 * r)
  end
  local tip = shaft:faces("bottom")
  name_faces(shaft, "shaft")
  tip:tag("tip")
  head:union(shaft)
end
if drive then
  local tool = prism(o.name .. "~drive", {n = 6, r = 0.95 * r, h = 2 * drive, at = {0, top, 0}})
  head:subtract(tool):untag("cut"):tag("drive")
end
return head
