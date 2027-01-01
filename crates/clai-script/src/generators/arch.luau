-- The opening stands on the position, and the stones surround it
local o = ...
local w, h, t, depth = o.size[1], o.size[2], o.ring, o.depth
if w <= 0 or h <= 0 or t <= 0 or depth <= 0 then
  error("the size, 'ring' and 'depth' must be larger than zero", 0)
end
if o.stones > 200 then error("'stones' must be at most 200", 0) end
local function outline(grow)
  return archway(o.size, {form = o.form, rise = o.rise, grow = grow, steps = 12})
end
local function plate(name, line, from, to)
  return sweep(name, line, {{0, 0, from}, {0, 0, to}})
end
local inner, outer = outline(0), outline(t)
inner[1][2], inner[#inner][2], outer[1][2], outer[#outer][2] = 0, 0, 0, 0
if o.stones == 0 then
  local line = table.clone(outer)
  for i = #inner, 1, -1 do table.insert(line, inner[i]) end
  local arch = plate(o.name, line, -depth / 2, depth / 2)
  local front, back = arch:faces("end"), arch:faces("start")
  arch:faces():untag()
  front:tag("front")
  back:tag("back")
  arch:faces("!front & !back"):tag("side")
  return arch
end

-- The straight sides and the arch in between
local has_piers = #inner > 4 and math.abs(inner[1][1] - inner[2][1]) < 1e-9
if #inner == 4 then error("a flat opening has no arch, use the form arch or pointed", 0) end
local function bend(line)
  return if has_piers then table.move(line, 2, #line - 1, 1, {}) else line
end
local gap = math.min(0.012, t / 20, w / 100)
-- Points at equal distances along a line
local function measure(line)
  local sums = {0}
  for i = 2, #line do
    sums[i] = sums[i - 1] + math.sqrt((line[i][1] - line[i - 1][1]) ^ 2 + (line[i][2] - line[i - 1][2]) ^ 2)
  end
  return sums
end
local function part(line, sums, from, to)
  local total, result = sums[#sums], {}
  local function at(length)
    for i = 2, #line do
      if length <= sums[i] or i == #line then
        local s = (length - sums[i - 1]) / (sums[i] - sums[i - 1])
        local a, b = line[i - 1], line[i]
        return {a[1] + (b[1] - a[1]) * s, a[2] + (b[2] - a[2]) * s}
      end
    end
  end
  table.insert(result, at(from * total))
  for i, p in line do
    -- Points close to an end would leave no space for the bevel
    if sums[i] > from * total + 3 * gap and sums[i] < to * total - 3 * gap then table.insert(result, p) end
  end
  table.insert(result, at(to * total))
  return result
end
local low, high = bend(inner), bend(outer)
local low_sums, high_sums = measure(low), measure(high)
local arch
local function add(stone, tag)
  stone:edges({sharp = 40}):bevel(gap)
  stone:faces():untag():tag(tag)
  if arch then arch:join(stone) else arch = stone end
end
for i = 1, o.stones do
  local from, to = (i - 1) / o.stones, i / o.stones
  local line, back = part(high, high_sums, from, to), part(low, low_sums, from, to)
  -- The stone in the middle is larger
  local is_key = o.stones % 2 == 1 and i == o.stones // 2 + 1
  local extra = if is_key then 0.15 * t else 0
  local stone_line = {}
  for _, p in line do table.insert(stone_line, {p[1], p[2] + extra}) end
  for k = #back, 1, -1 do table.insert(stone_line, back[k]) end
  local out = depth / 2 + extra / 2
  add(plate(if arch then o.name .. "~stone" else o.name, stone_line, -out, out), if is_key then "key" else "stone")
end
if has_piers then
  local height = inner[2][2]
  local rows = math.max(1, math.round(height / (1.2 * t)))
  for _, side in {-1, 1} do
    for row = 1, rows do
      add(box(o.name .. "~stone", {
        t, height / rows, depth, at = {side * (w + t) / 2, (row - 0.5) * height / rows, 0},
      }), "pier")
    end
  end
end
return arch
