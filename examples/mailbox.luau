-- A mailbox on a wooden post with an open door and a flag, 1.3 m high, written for several programs.
-- Run it with: clai run examples/mailbox.luau

local w, h, length = 0.17, 0.2, 0.48
local r, straight = w / 2, h - w / 2
local post_h, post_w = 1.08, 0.09
local sheet = 0.003

local mailbox = group("mailbox")

-- The post, and a board with a brace that carries the box
local post = box("post", {post_w, post_h, post_w, at = {0, post_h / 2, 0}, parent = mailbox})
local board = box("board", {0.13, 0.025, 0.42, at = {0, post_h + 0.01, 0.02}, parent = mailbox})
local brace = shape("brace", {{0, 0}, {0.03, 0}, {0.14, 0.14}, {0.14, 0.17}, {0, 0.03}},
  {depth = 0.04, at = {0, post_h - 0.171, post_w / 2 - 0.002}, rot = {0, -90, 0}, parent = mailbox})
for _, part in {post, board, brace} do
  part:edges({sharp = 30}):bevel(0.004, {seg = 2})
  part:faces():tag("mat.wood")
end

-- Seen from the front, the box is a rectangle with half a circle on top
local function arch(radius)
  local points = {{-radius, 0}, {radius, 0}}
  for i = 0, 24 do
    local angle = math.pi * i / 24
    table.insert(points, {radius * math.cos(angle), straight + radius * math.sin(angle)})
  end
  return points
end

local floor_y = post_h + 0.0225
local body = shape("body", arch(r), {depth = length, at = {0, floor_y, 0.02}, parent = mailbox})
body:faces("front"):delete()
body:solidify(sheet)
body:faces("back"):outline():bevel(0.004, {seg = 2})
-- Two beads make the sheet stiff
local ring = {}
for i, point in arch(r) do ring[i] = {point[1], point[2], 0} end
for i, z in {-0.12, 0.13} do
  local bead = sweep("bead" .. i, circle(0.004, {seg = 10}), ring, {closed = true, at = {0, floor_y, z}, parent = mailbox})
  bead:faces():tag("mat.paint")
end
body:faces():tag("mat.paint")

-- The door turns around its lower edge. Its rim reaches over the box
local front = 0.02 + length / 2
local door = shape("door", arch(r + 0.006), {depth = 0.022, at = {0, floor_y, front - 0.004}, parent = mailbox})
door:faces("back"):inset(0.004):extrude(-0.018)
door:faces("front"):inset(0.014):extrude(-0.003)
door:edges({sharp = 40}):bevel(0.0012, {seg = 2})
door:faces():tag("mat.paint")
local pull = handle("pull", {w = 0.05, h = 0.02, r = 0.004, foot = 0.008,
  at = {0, floor_y + h - 0.05, front + 0.003}, rot = {90, 0, 0}, parent = mailbox})
pull:faces():tag("mat.steel")
pull:parent(door)
door:pivot({0, floor_y, front}):rotate({55, 0, 0})

-- The flag is on the right and can be turned down
local flag_at = vec(r + 0.006, floor_y + 0.07, 0.09)
local flag = shape("flag", fillet({{-0.009, -0.012}, {0.009, -0.012}, {0.009, 0.1}, {0.07, 0.1}, {0.07, 0.15}, {-0.009, 0.15}}, {0.008, 0.008, 0.002, 0.006, 0.006, 0.006}),
  {depth = 0.003, at = flag_at, rot = {0, 90, 0}, parent = mailbox})
flag:edges({sharp = 40}):bevel(0.0008)
flag:faces():tag("mat.red")
local spacer = cylinder("spacer", {r = 0.007, h = 0.008, seg = 16, at = {0, 0, -0.004}, rot = {90, 0, 0}, parent = flag})
local screw = bolt("screw", {r = 0.005, head = "round", at = {0, 0, 0.0014}, rot = {90, 0, 0}, parent = flag})
for _, part in {spacer, screw} do part:faces():tag("mat.steel") end

expect(mailbox, {size = {0.19, 1.32, 0.65}, tolerance = 0.01, tris = 6000, connected = true, clean = true})
print(mailbox:bounds().size)

-- Each program gets its own axes and unit, so that it does not have to turn or scale anything.
-- A glTF file is the same for all of them.
export("mailbox.glb", mailbox)
local files = {
  {"mailbox_blender.usdc", "blender"},
  {"mailbox_maya.fbx", "maya"},
  {"mailbox_unity.fbx", "unity"},
  {"mailbox_unreal.fbx", "unreal"},
}
for _, file in files do
  local path, app = file[1], file[2]
  export(path, mailbox, {app = app})
  -- Read again, each file gives the same model
  local copy = import(path, {app = app})
  local difference = copy:bounds().size - mailbox:bounds().size
  assert(vector.magnitude(difference) < 0.0001, path)
  copy:delete()
end
