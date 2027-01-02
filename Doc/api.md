# Script reference

<!-- Generated from the API registry. Update it with: UPDATE_DOCS=1 cargo test -p clai-script -->

## basics

Scripts are written in Luau. A script either succeeds or changes nothing.

Units are metres and degrees. Y is up, +Z is front, +X is right.

    local crate = box("crate", {1, 0.6, 0.6, at = {0, 0.3, 0}})
    crate:faces("front"):tag("panel")
    print(crate:bounds().size)

- Options go into a table. Values without a name belong to the main option, here size.
- Functions of objects and selections need a colon and can be chained.
- A vector is {x, y, z} or vec(x, y, z). Only vec values can be added and multiplied.
- Shapes name their faces, so elements are selected by tag and never by number.
- Tag queries: "top | front" either, "side & !panel" both conditions, "side*" any ending,
  "!*" without tags.
- Selections of the same object can be combined: a + b either, a - b without, a * b both.
- Edges between two sides: crate:faces("top"):edges() * crate:faces("front"):edges()
- Other ways to select: crate:edges({sharp = 30}), crate:faces({normal = {0, 1, 0}}),
  crate:verts({y = {0, 0.1}}), crate:faces({near = {0, 0.5, 0}}),
  crate:faces():where(function(f) return f.center.x > 0 and f.size < 0.1 end)
- Edits keep the tags of all faces that were there before. New faces are tagged wall, rim, fill,
  bridge, bevel, cut or inside. Selections stay valid, so steps can be chained:
  crate:faces("front"):inset(0.05):extrude(-0.02)
- Bevel last: crate:edges({sharp = 30}):bevel(0.01)
- Luau needs brackets to index a new table, ({1, 2})[i], and a semicolon before a line that starts
  with a bracket.

## shapes

Create objects.

### box

```
box(name, {size, seg=1, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a box with the face tags right (+X), left, top, bottom, front (+Z), back, and side for all but top and bottom.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, y, z} or number | required | width, height and depth |
| `seg` | whole number or {x, y, z} | `1` | number of segments along each axis |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
box("crate", {1, 0.6, 0.6, seg = {4, 2, 2}, anchor = "bottom"})
```

### plane

```
plane(name, {size, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a flat rectangle with one face that looks up. Its tag is top, those of the edges are front, back, right and left.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, z} or number | required | width and depth |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
plane("floor", {4, 3})
```

### grid

```
grid(name, {size, seg, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a flat rectangle that is divided into faces. Tags are the same as for plane.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, z} or number | required | width and depth |
| `seg` | whole number or {x, z} | required | number of faces along each side |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
grid("ground", {10, 10, seg = 20})
```

### cylinder

```
cylinder(name, {r, h, seg=32, hseg=1, caps=true, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a cylinder along Y with the face tags side, top and bottom.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `r` | number | required | radius |
| `h` | number | required | height |
| `seg` | whole number | `32` | number of segments around the axis |
| `hseg` | whole number | `1` | number of segments along the height |
| `caps` | true or false | `true` | whether the ends are closed |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
cylinder("wheel", {r = 0.3, h = 0.1, rot = {0, 0, 90}})
```

### cone

```
cone(name, {r, r2=0, h, seg=32, hseg=1, caps=true, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a cone or truncated cone along Y with the face tags side, top and bottom.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `r` | number | required | radius at the bottom |
| `r2` | number | `0` | radius at the top |
| `h` | number | required | height |
| `seg` | whole number | `32` | number of segments around the axis |
| `hseg` | whole number | `1` | number of segments along the height |
| `caps` | true or false | `true` | whether the ends are closed |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
cone("lampshade", {r = 0.2, r2 = 0.12, h = 0.2, caps = false})
```

### sphere

```
sphere(name, {r, seg=32, rings=16, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a sphere around the Y axis with the face tags upper, lower, and top and bottom at the poles.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `r` | number | required | radius |
| `seg` | whole number | `32` | number of segments around the axis |
| `rings` | whole number | `16` | number of segments from pole to pole |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
sphere("ball", {r = 0.11, at = {0, 0.11, 0}})
```

### torus

```
torus(name, {r, tube, seg=48, tseg=16, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a ring around the Y axis with the face tags outer, inner, upper and lower.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `r` | number | required | radius to the middle of the tube |
| `tube` | number | required | radius of the tube |
| `seg` | whole number | `48` | number of segments around the axis |
| `tseg` | whole number | `16` | number of segments around the tube |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
torus("tyre", {r = 0.3, tube = 0.08, rot = {90, 0, 0}})
```

### prism

```
prism(name, {n, r, h, caps=true, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a regular prism along Y with the face tags top, bottom, side, and side1, side2 and so on, from the front towards +X. Six sides make a hexagonal nut.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `n` | whole number | required | number of sides |
| `r` | number | required | distance of the corners from the axis |
| `h` | number | required | height |
| `caps` | true or false | `true` | whether the ends are closed |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
prism("nut", {n = 6, r = 0.01, h = 0.008})
```

### mesh

```
mesh(name, {verts, faces, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates an object from points and faces. Places where more than two faces meet at an edge are cut open.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `verts` | list of {x, y, z} | required | the points |
| `faces` | list of faces, each a list of point numbers | required | for each face the numbers of its points, starting at 1, counter-clockwise as seen from outside |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
mesh("wedge", {
  verts = {{0, 0, 0}, {1, 0, 0}, {0, 1, 0}, {0, 0, 1}, {1, 0, 1}, {0, 1, 1}},
  faces = {{4, 5, 6}, {1, 3, 2}, {1, 2, 5, 4}, {2, 3, 6, 5}, {3, 1, 4, 6}},
})
```

### group

```
group(name, [objects], {at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates an object without a mesh that other objects move with. The objects keep their place in the scene.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `objects` | object or list of objects |  | objects to put into the group |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local a = box("seat", {0.4, 0.05, 0.4, at = {0, 0.45, 0}})
local b = box("back", {0.4, 0.5, 0.05, at = {0, 0.7, -0.2}})
group("chair", {a, b}):move({2, 0, 0})
```

## scene

Find existing objects.

### get

```
get(name) -> object
```

Returns the object with this name. It is an error if there is none.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | name of the object |

```lua
box("crate", 1)
get("crate"):move({0, 1, 0})
```

### find

```
find([pattern]) -> list of objects
```

Returns all objects whose name matches, in the order of creation.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `pattern` | text | `"*"` | name in which * stands for any characters |

```lua
for i = 1, 3 do box("step" .. i, 1) end
for i, step in find("step*") do step:move({i, 0, 0}) end
```

### vec

```
vec(x, y, z) -> vector
```

Creates a vector for calculations. It has the fields x, y and z.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `x` | number | required | to the right |
| `y` | number | required | up |
| `z` | number | required | to the front |

```lua
local middle = (vec(0, 0, 0) + vec(1, 2, 3)) / 2
print(middle.y)
```

## object

Move, measure and organise objects, and select parts of them.

### name

```
object:name() -> text
```

Returns the name.

```lua
print(box("crate", 1):name())
```

### rename

```
object:rename(name) -> object
```

Changes the name.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | new unique name |

```lua
box("crate", 1):rename("chest")
```

### move

```
object:move(by) -> object
```

Moves the object along the axes of its parent.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `by` | {x, y, z} | required | distance along each axis |

```lua
box("crate", 1):move({0, 0.5, 0})
```

### rotate

```
object:rotate(degrees, [around]) -> object
```

Turns the object further, around the axes of its parent.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `degrees` | {x, y, z} | required | degrees around X, then Y, then Z |
| `around` | {x, y, z} |  | fixed point relative to the parent, the position of the object if missing |

```lua
for i = 1, 6 do
  box("tooth" .. i, {0.1, 0.1, 0.2, at = {0, 0, 1}}):rotate({0, i * 60, 0}, {0, 0, 0})
end
```

### scale

```
object:scale(factor) -> object
```

Scales the object further, along its own axes. A negative factor mirrors it.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `factor` | {x, y, z} or number | required | factor for each axis or for all |

```lua
box("crate", 1):scale({2, 1, 1}):scale(0.5)
```

### position

```
object:position([value]) -> object or vector
```

Sets or returns the position relative to the parent.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `value` | {x, y, z} |  | new position |

```lua
local crate = box("crate", 1):position({0, 0.5, 0})
print(crate:position())
```

### rotation

```
object:rotation([degrees]) -> object or vector
```

Sets or returns the rotation relative to the parent.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `degrees` | {x, y, z} |  | degrees around X, then Y, then Z |

```lua
local crate = box("crate", 1):rotation({0, 45, 0})
print(crate:rotation().y)
```

### parent

```
object:parent([object]) -> object
```

Sets the parent without moving the object, or returns it. Without a parent it returns nil.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `object` | object or its name |  | object this one shall move with |

```lua
local car = box("car", {2, 1, 4})
local wheel = cylinder("wheel", {r = 0.3, h = 0.2, at = {1, -0.5, 1}}):parent(car)
print(wheel:parent():name())
```

### unparent

```
object:unparent() -> object
```

Detaches the object from its parent without moving it.

```lua
local car = box("car", 1)
box("trailer", {1, 1, 2, parent = car}):unparent()
```

### children

```
object:children() -> list of objects
```

Returns the objects directly below this one.

```lua
local car = box("car", 1)
box("door", {0.1, 1, 1, parent = car})
print(#car:children())
```

### duplicate

```
object:duplicate(name) -> object
```

Copies the object with everything below it and returns the copy.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the copy |

```lua
box("post", {0.1, 1, 0.1}):duplicate("post2"):move({2, 0, 0})
```

### delete

```
object:delete()
```

Deletes the object and everything below it.

```lua
box("helper", 1):delete()
```

### flip

```
object:flip() -> object
```

Turns all faces inside out.

```lua
box("room", {4, 2.5, 5}):flip()
```

### bounds

```
object:bounds() -> {min, max, size, center}
```

Measures the box around the object and everything below it, in scene coordinates.

```lua
print(box("crate", {1, 0.6, 0.6}):bounds().size.x)
```

### stats

```
object:stats() -> {verts, edges, faces, tris, quads, ngons, triangles, closed, area, volume}
```

Counts the elements of the mesh and measures it in scene coordinates. Every face is one of tris, quads and ngons, while triangles is what engines draw. The volume is missing if the mesh is not closed, and negative if it is inside out.

```lua
print(cylinder("can", {r = 0.03, h = 0.1}):stats())
```

### tags

```
object:tags() -> {faces, edges, verts}
```

Returns how many faces, edges and vertices have each tag.

```lua
print(box("crate", 1):tags().faces.side)
```

### faces

```
object:faces([query], {[normal], within=30, [x], [y], [z], [border], [near]}) -> selection
```

Selects faces by tag, direction and place. All conditions have to be met.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `query` | text |  | tag or tag query, all if missing |
| `normal` | {x, y, z} |  | direction the elements face |
| `within` | number | `30` | largest angle to that direction in degrees |
| `x` | {from, to} |  | elements that lie completely between |
| `y` | {from, to} |  | the same for the height |
| `z` | {from, to} |  | the same for the depth |
| `border` | true or false |  | whether they are on an open border |
| `near` | {x, y, z} |  | only the one closest to this point |

```lua
local crate = box("crate", {1, 1, 1, seg = 2})
print(#crate:faces("side & !front"), #crate:faces({normal = {0, 1, 0}}))
```

### edges

```
object:edges([query], {[sharp], [normal], within=30, [x], [y], [z], [border], [near]}) -> selection
```

Selects edges by tag, angle, direction and place. The edges of tagged faces are faces(query):edges().

| Name | Value | Default | Meaning |
|---|---|---|---|
| `query` | text |  | tag or tag query, all if missing |
| `sharp` | number |  | smallest angle in degrees between the two faces, 0 if they are flat |
| `normal` | {x, y, z} |  | direction the elements face |
| `within` | number | `30` | largest angle to that direction in degrees |
| `x` | {from, to} |  | elements that lie completely between |
| `y` | {from, to} |  | the same for the height |
| `z` | {from, to} |  | the same for the depth |
| `border` | true or false |  | whether they are on an open border |
| `near` | {x, y, z} |  | only the one closest to this point |

```lua
local crate = box("crate", {1, 1, 1, seg = 2})
crate:edges({sharp = 30, y = {0.5, 0.5}}):tag("rim")
```

### verts

```
object:verts([query], {[normal], within=30, [x], [y], [z], [border], [near]}) -> selection
```

Selects vertices by tag, direction and place. The vertices of tagged faces are faces(query):verts().

| Name | Value | Default | Meaning |
|---|---|---|---|
| `query` | text |  | tag or tag query, all if missing |
| `normal` | {x, y, z} |  | direction the elements face |
| `within` | number | `30` | largest angle to that direction in degrees |
| `x` | {from, to} |  | elements that lie completely between |
| `y` | {from, to} |  | the same for the height |
| `z` | {from, to} |  | the same for the depth |
| `border` | true or false |  | whether they are on an open border |
| `near` | {x, y, z} |  | only the one closest to this point |

```lua
print(#box("crate", 1):verts({x = {0, math.huge}}))
```

### raycast

```
object:raycast(from, direction) -> {face, point, normal, distance} or nil
```

Finds the first face of the object on a ray. The face is a selection.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `from` | {x, y, z} | required | start of the ray in scene coordinates |
| `direction` | {x, y, z} | required | where it goes |

```lua
local ball = sphere("ball", {r = 1})
local hit = ball:raycast({0.2, 5, 0}, {0, -1, 0})
if hit then sphere("knob", {r = 0.1, at = hit.point}) end
```

## selection

Tag, measure and combine faces, edges and vertices. Positions are in scene coordinates.

### tag

```
selection:tag(tag) -> selection
```

Adds a tag. An element can have any number of tags.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `tag` | text | required | letters, digits, _ - and . |

```lua
box("crate", 1):faces("front"):tag("panel")
```

### untag

```
selection:untag([tag]) -> selection
```

Removes a tag.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `tag` | text |  | all tags if missing |

```lua
box("crate", 1):faces("top"):untag("top")
```

### count

```
selection:count() -> number
```

Returns the number of elements, like #selection.

```lua
print(box("crate", 1):faces():count())
```

### faces

```
selection:faces([query], {any=false, [normal], within=30, [x], [y], [z], [border], [near]}) -> selection
```

Selects the faces whose edges or vertices are all selected, or filters faces.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `query` | text |  | tag or tag query, all if missing |
| `any` | true or false | `false` | also elements that are only partly selected |
| `normal` | {x, y, z} |  | direction the elements face |
| `within` | number | `30` | largest angle to that direction in degrees |
| `x` | {from, to} |  | elements that lie completely between |
| `y` | {from, to} |  | the same for the height |
| `z` | {from, to} |  | the same for the depth |
| `border` | true or false |  | whether they are on an open border |
| `near` | {x, y, z} |  | only the one closest to this point |

```lua
local crate = box("crate", 1)
print(#crate:faces("top"):verts():faces({any = true}))
```

### edges

```
selection:edges([query], {any=false, [sharp], [normal], within=30, [x], [y], [z], [border], [near]}) -> selection
```

Selects the edges of the faces, or the edges with both vertices selected, or filters edges.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `query` | text |  | tag or tag query, all if missing |
| `any` | true or false | `false` | also elements that are only partly selected |
| `sharp` | number |  | smallest angle in degrees between the two faces, 0 if they are flat |
| `normal` | {x, y, z} |  | direction the elements face |
| `within` | number | `30` | largest angle to that direction in degrees |
| `x` | {from, to} |  | elements that lie completely between |
| `y` | {from, to} |  | the same for the height |
| `z` | {from, to} |  | the same for the depth |
| `border` | true or false |  | whether they are on an open border |
| `near` | {x, y, z} |  | only the one closest to this point |

```lua
local crate = box("crate", 1)
print(#(crate:faces("top"):edges() * crate:faces("front"):edges()))
```

### verts

```
selection:verts([query], {[normal], within=30, [x], [y], [z], [border], [near]}) -> selection
```

Selects the vertices of the faces or edges, or filters vertices.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `query` | text |  | tag or tag query, all if missing |
| `normal` | {x, y, z} |  | direction the elements face |
| `within` | number | `30` | largest angle to that direction in degrees |
| `x` | {from, to} |  | elements that lie completely between |
| `y` | {from, to} |  | the same for the height |
| `z` | {from, to} |  | the same for the depth |
| `border` | true or false |  | whether they are on an open border |
| `near` | {x, y, z} |  | only the one closest to this point |

```lua
print(#box("crate", 1):faces("top"):verts())
```

### where

```
selection:where(test) -> selection
```

Keeps the elements for which a function returns true.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `test` | function | required | gets each element with its center, normal, size and bounds, and its number, returns true to keep it |

```lua
local ball = sphere("ball", {r = 1})
ball:faces():where(function(f) return f.center.x > f.center.y end):tag("half")
```

### each

```
selection:each() -> list of selections
```

Splits the selection into one for each element, for loops.

```lua
for i, face in box("crate", 1):faces("side"):each() do
  sphere("knob" .. i, {r = 0.05, at = face:center()})
end
```

### loop

```
selection:loop() -> selection
```

Continues each edge straight on in both directions, across vertices with four edges. Border edges follow the border.

```lua
local can = cylinder("can", {r = 0.1, h = 0.3, hseg = 3})
can:edges({near = {0, 0.05, 0.1}}):loop():tag("ring")
```

### ring

```
selection:ring() -> selection
```

Continues each edge to the opposite edges of the quads next to it, like the rungs of a ladder.

```lua
print(#box("crate", 1):edges({near = {0.5, 0, 0.5}}):ring())
```

### grow

```
selection:grow([steps]) -> selection
```

Adds the neighbours, which are all elements that share a vertex.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `steps` | whole number | `1` | how often |

```lua
print(#sphere("ball", {r = 1}):faces("top"):grow(2))
```

### shrink

```
selection:shrink([steps]) -> selection
```

Removes the outermost elements. It is the opposite of grow.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `steps` | whole number | `1` | how often |

```lua
print(#sphere("ball", {r = 1}):faces("upper"):shrink(2))
```

### outline

```
selection:outline() -> selection
```

Selects the edges around the faces.

```lua
box("crate", {1, 1, 1, seg = 2}):faces("top"):outline():tag("rim")
```

### connected

```
selection:connected([angle]) -> selection
```

Adds everything that is connected with the selection.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `angle` | number | `180` | faces only spread across edges up to this angle |

```lua
local can = cylinder("can", {r = 0.1, h = 0.3})
print(#can:faces({near = {0, 0, 0.1}}):connected(30))
```

### center

```
selection:center() -> vector
```

Returns the centre of the area, the lines or the points.

```lua
local crate = box("crate", 1)
sphere("knob", {r = 0.05, at = crate:faces("top"):center()})
```

### normal

```
selection:normal() -> vector
```

Returns the average direction the faces look in. It has the length 1.

```lua
local top = box("crate", 1):faces("top")
box("lid", {1, 0.1, 1, at = top:center() + top:normal() * 0.05})
```

### size

```
selection:size() -> number
```

Returns the area of faces or the length of edges.

```lua
print(box("crate", {1, 2, 3}):faces("top"):size())
```

### bounds

```
selection:bounds() -> {min, max, size, center}
```

Measures the box around the elements.

```lua
print(box("crate", 1):faces("top"):bounds().min.y)
```

## edit

Change the shape of selected parts. Lengths and directions are in scene coordinates.

### extrude

```
selection:extrude(distance, {[dir], each=false}) -> selection, walls
```

Moves faces and connects them with their surroundings by new faces, tagged wall. Returns the moved faces and the walls.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `distance` | number | required | how far, negative to push the faces in |
| `dir` | {x, y, z} |  | direction, along the normals if missing |
| `each` | true or false | `false` | every face separately instead of connected faces together |

```lua
local crate = box("crate", 1)
crate:faces("front"):inset(0.1):extrude(-0.05):tag("panel")
local cap, walls = crate:faces("top"):extrude(0.2)
walls:tag("rim")
```

### inset

```
selection:inset(width, {depth=0, each=false}) -> selection, rim
```

Shrinks faces and surrounds them with new faces, tagged rim. Returns the inner faces and the rim.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `width` | number | required | width of the new faces |
| `depth` | number | `0` | also moves the inner faces outwards, negative for inwards |
| `each` | true or false | `false` | every face separately instead of connected faces together |

```lua
local door = box("door", {0.9, 2, 0.05})
door:faces("front"):inset(0.12, {depth = -0.01}):inset(0.05):extrude(0.01)
```

### delete

```
selection:delete()
```

Deletes the faces, or all faces that touch the edges or vertices.

```lua
box("tray", {0.4, 0.05, 0.3}):faces("top"):delete()
```

### dissolve

```
selection:dissolve() -> selection
```

Joins the faces next to the edges, around the vertices or in the selection, without changing the shape. Returns the joined faces.

```lua
local crate = box("crate", {1, 1, 1, seg = 4})
crate:faces("front"):dissolve()
```

### collapse

```
selection:collapse() -> selection
```

Shrinks each connected part of the selection to one vertex in its middle. Returns these vertices.

```lua
box("roof", {4, 2, 3}):faces("top"):collapse()
```

### fill

```
selection:fill() -> selection
```

Closes the holes that the edges belong to with new faces, tagged fill. Returns them.

```lua
local pipe = cylinder("pipe", {r = 0.1, h = 1, caps = false})
pipe:edges({border = true}):fill()
```

### bridge

```
selection:bridge({seg=1}) -> selection
```

Connects two holes with new faces, tagged bridge. For edges, select the borders of both holes. Two groups of faces are removed first, which cuts a tunnel or joins two parts. Returns the new faces.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `seg` | whole number | `1` | number of faces from one side to the other |

```lua
local frame = box("frame", {1, 1, 0.1})
frame:faces("front | back"):inset(0.1):bridge()
```

### bevel

```
selection:bevel(width, {seg=1, profile=0.5}) -> selection
```

Replaces edges or vertices by narrow faces, tagged bevel, which also get the tags of the edge. A width that does not fit is reduced, with a warning. Returns the new faces. Bevel all edges that meet at a corner in one call.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `width` | number | required | distance of the new edges from the old ones |
| `seg` | whole number | `1` | number of faces across, 1 for a flat bevel, 4 or more look round |
| `profile` | number | `0.5` | 0.5 is round, 0.25 flat, 1 keeps the old corner, less than 0.25 is hollow |

```lua
local crate = box("crate", 1)
crate:edges({sharp = 30}):bevel(0.02, {seg = 3})
box("table", {1, 0.04, 1}):faces("top"):outline():bevel(0.01)
```

### loop_cut

```
selection:loop_cut([count], {[at]}) -> selection
```

Cuts across the edges and on through the rows of quads next to them, usually once around the object. Returns the new edges.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `count` | whole number | `1` | number of cuts at equal distances |
| `at` | number or list of numbers |  | positions of the cuts instead, from 0 to 1 in the direction of +X, +Y or +Z |

```lua
local post = box("post", {0.1, 1, 0.1})
post:edges({near = {0.05, 0, 0.05}}):loop_cut({at = {0.1, 0.9}})
post:faces("side", {y = {-0.4, 0.4}}):extrude(-0.02)
```

### cut

```
selection:cut(point, normal) -> selection
```

Cuts the faces where they cross a plane. Returns the edges on the plane.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `point` | {x, y, z} | required | any point on the plane |
| `normal` | {x, y, z} | required | direction perpendicular to it |

```lua
local wall = box("wall", {4, 2.5, 0.2})
wall:faces("front"):cut({0, 0.3, 0}, {0, 1, 0}):tag("line")
```

### cut

```
object:cut(point, normal, {keep="both", fill=true}) -> edges, fill
```

Cuts the whole object along a plane, and removes one side if wanted. The cut is closed by faces with the tag fill. Returns the edges on the plane and these faces.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `point` | {x, y, z} | required | any point on the plane |
| `normal` | {x, y, z} | required | direction perpendicular to it |
| `keep` | "both" or "front" or "back" | `"both"` | what remains, the normal points to the front |
| `fill` | true or false | `true` | whether to close the cut if only one side remains |

```lua
local ball = sphere("bowl", {r = 0.2})
local rim, top = ball:cut({0, 0, 0}, {0, 1, 0}, {keep = "back"})
top:inset(0.02):extrude(-0.1)
```

### move

```
selection:move(by, {falloff=0}) -> selection
```

Moves the selected part. The faces around it stretch, use extrude to add new ones.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `by` | {x, y, z} | required | distance along each axis of the scene |
| `falloff` | number | `0` | distance up to which vertices nearby follow, less the farther away they are |

```lua
local roof = box("roof", {4, 1, 6, seg = {2, 1, 1}})
roof:edges({near = {0, 0.5, 0}}):move({0, 1.5, 0})
local ground = grid("ground", {10, 10, seg = 40})
ground:verts({near = {2, 0, 1}}):move({0, 1, 0}, {falloff = 3})
```

### rotate

```
selection:rotate(degrees, [around], {falloff=0}) -> selection
```

Turns the selected part around the axes of the scene.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `degrees` | {x, y, z} | required | degrees around X, then Y, then Z |
| `around` | {x, y, z} |  | fixed point in the scene, the centre of the selection if missing |
| `falloff` | number | `0` | distance up to which vertices nearby follow, less the farther away they are |

```lua
local chest = box("chest", 1)
chest:faces("top"):rotate({0, 0, 10})
```

### scale

```
selection:scale(factor, [around], {falloff=0}) -> selection
```

Scales the selected part along the axes of the scene. A factor of 0 makes it flat.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `factor` | {x, y, z} or number | required | factor for each axis or for all |
| `around` | {x, y, z} |  | fixed point in the scene, the centre of the selection if missing |
| `falloff` | number | `0` | distance up to which vertices nearby follow, less the farther away they are |

```lua
local vase = cylinder("vase", {r = 0.1, h = 0.4, seg = 24, hseg = 8})
vase:edges({y = {0.09, 0.11}}):scale({0.5, 1, 0.5}, {falloff = 0.15})
local rock = sphere("rock", {r = 0.5, at = {1, 0, 0}})
rock:verts({y = {-0.5, -0.3}}):scale({1, 0, 1})
```

## boolean

Combine closed objects. They return the faces that come from the others.

### subtract

```
object:subtract(others, {keep=false}) -> selection
```

Cuts other objects out of this one, for holes, slots and recesses. The new faces have the tag cut and the tags that you gave the others, but no names such as top. Cutters should stick out where they shall cut through.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `others` | object or list of objects | required | one or several objects, all at once is faster and cleaner |
| `keep` | true or false | `false` | whether the others stay, otherwise they are deleted and objects below them move to their parents |

```lua
local crate = box("crate", {1, 0.6, 0.6})
local drill = cylinder("drill", {r = 0.1, h = 1, rot = {90, 0, 0}})
crate:subtract(drill):outline():bevel(0.01)
```

### union

```
object:union(others, {keep=false}) -> selection
```

Joins other objects with this one and removes everything inside. All faces keep their tags. Faces in one plane stay separate until you dissolve them.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `others` | object or list of objects | required | one or several objects, all at once is faster and cleaner |
| `keep` | true or false | `false` | whether the others stay, otherwise they are deleted and objects below them move to their parents |

```lua
local mug = cylinder("mug", {r = 0.04, h = 0.1})
mug:union(torus("handle", {r = 0.025, tube = 0.006, at = {0.045, 0, 0}, rot = {90, 0, 0}}))
```

### intersect

```
object:intersect(others, {keep=false}) -> selection
```

Keeps only what this object has in common with all others. Faces of the others are tagged like those of subtract.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `others` | object or list of objects | required | one or several objects, all at once is faster and cleaner |
| `keep` | true or false | `false` | whether the others stay, otherwise they are deleted and objects below them move to their parents |

```lua
box("lens", {1, 1, 0.3}):intersect(sphere("ball", {r = 0.4}))
```

## files

Read and write .glb, .gltf, .obj, .fbx, .usd, .usdz, .dae, .stl, .ply and .3mf files below the working directory.

### export

```
export(path, [objects], {[app], [up], [unit]})
```

Writes objects to a file, also as an app expects it. Existing files are replaced, but only if the whole script succeeds. Tags such as mat.wood become materials. A warning tells what a format cannot store. OBJ keeps faces of any size and their tags as groups, but no hierarchy, and no tags if it is for an app. glTF keeps the hierarchy, but only triangles. FBX, USD and DAE keep both. USD can also be .usda, which is text, or .usdc. STL and 3MF are for 3D printing, in millimetres with Z up. PLY keeps one mesh with colours. glTF and 3MF are the same for every app.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `path` | text | required | file name with extension |
| `objects` | object or list of objects |  | objects to export with everything below them, all if missing |
| `app` | "blender" or "maya" or "unity" or "godot" or "unreal" |  | program the file is for, sets the axes and the unit so that it does not have to turn or scale anything |
| `up` | "y" or "z" |  | axis of the file that points up |
| `unit` | number |  | length of one unit of the file in metres, such as 0.01 |

```lua
local crate = box("crate", 1)
export("crate.glb")
export("models/crate.fbx", crate, {app = "unreal"})
```

### import

```
import(path, {[app], [up], [unit]}) -> object
```

Adds the content of a file and returns the new object. Several objects are put into a group with the name of the file. Names that already exist get a number. Names of materials become face tags such as mat.wood.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `path` | text | required | file name with extension |
| `app` | "blender" or "maya" or "unity" or "godot" or "unreal" |  | program the file comes from, needed for OBJ, STL and PLY and for models from Unreal, which look along X |
| `up` | "y" or "z" |  | axis of the file that points up, if it is not read correctly |
| `unit` | number |  | length of one unit of the file in metres, if the size is wrong |

```lua
box("crate", 1)
export("crate.obj")
print(import("crate.obj"):tags().faces.side)
```

## place

Put objects onto, beside or against each other. Objects take everything below them along.

```lua
local cabinet = box("sideboard", {1.2, 0.8, 0.4, anchor = "bottom"})
-- From above until it touches, and with its back against a side
cylinder("vase", {r = 0.05, h = 0.25}):place_on(cabinet, {at = {0.4, 0, 0}})
box("sign", {0.3, 0.1, 0.01}):place_on(cabinet:faces("front"), {side = "back"})
box("plinth", {1.1, 0.05, 0.35}):align(cabinet, {x = "center", y = "before", z = "min"})
```

### place_on

```
object:place_on(target, {[at], [side], spin=0, offset=0, sink=false}) -> object
```

Puts the object onto another one or against faces. On an object, it comes from above and stops where both touch, and it stays as it is turned. On faces, it turns so that its underside or the given side touches them. Its front looks down then if it stands on a wall.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `target` | object, its name or a selection | required | what it shall stand on or lie against |
| `at` | {x, y, z} |  | place in scene coordinates, without it the object keeps its place above another object, or goes to the centre of faces |
| `side` | "bottom" or "top" or "back" or "front" or "left" or "right" or "origin" |  | side of the object that touches the surface, for example back for a picture on a wall or top for a lamp below a ceiling. With origin, the surface goes through its position, for bolts with a shaft |
| `spin` | number | `0` | degrees around the direction away from the surface |
| `offset` | number | `0` | distance from the surface, negative to sink in |
| `sink` | true or false | `false` | go down until no point of the underside hangs in the air, for uneven ground |

```lua
local desk = box("desk", {1.4, 0.75, 0.7, anchor = "bottom"})
local lamp = cylinder("lamp", {r = 0.08, h = 0.3}):place_on(desk, {at = {0.5, 0, -0.2}})
bolt("knob", {r = 0.01, head = "round"}):place_on(desk:faces("front"))
local wall = box("wall", {3, 2.5, 0.1, at = {0, 1.25, -0.5}})
box("picture", {0.6, 0.4, 0.03}):place_on(wall:faces("front"), {at = {0, 1.6, 0}, side = "back"})
```

### attach

```
object:attach(own, to, {spin=0, offset=0, follow=true}) -> object
```

Moves and turns the object until its own faces lie against other ones, centre on centre, and makes it move with the other object from then on.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `own` | selection or tag query | required | faces of this object that shall touch |
| `to` | object, its name or a selection | required | faces of the other object |
| `spin` | number | `0` | degrees around the direction away from the surface |
| `offset` | number | `0` | distance from the surface, negative to sink in |
| `follow` | true or false | `true` | whether the other object becomes the parent |

```lua
local trunk = pipe("trunk", {{0, 0, 0}, {0, 1, 0}, {0.5, 1.5, 0}}, {r = 0.1})
pipe("branch", {{0, 0, 0}, {0, 0.6, 0}, {0.3, 0.9, 0}}, {r = 0.1}):attach("start", trunk:faces("end"))
```

### align

```
object:align(to, {[x], [y], [z], gap=0}) -> object
```

Moves the object so that its bounding box lines up with that of another object or selection. Axes that are not given stay as they are.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `to` | object, its name or a selection | required | what it is compared with |
| `x` | "min" or "center" or "max" or "before" or "after" |  | min, center and max bring the same sides or the middles in line, before and after put it next to the other one on the side of smaller or larger values |
| `y` | "min" or "center" or "max" or "before" or "after" |  | the same for the height, after is on top |
| `z` | "min" or "center" or "max" or "before" or "after" |  | the same for the depth, after is in front |
| `gap` | number | `0` | distance for before and after |

```lua
local cabinet = box("cabinet", {0.8, 0.9, 0.5, at = {2, 0.45, 0}})
box("shelf", {0.4, 0.02, 0.3}):align(cabinet, {x = "after", y = "max", z = "min"})
box("lid", {0.8, 0.03, 0.5}):align(cabinet, {x = "center", y = "after", z = "center", gap = 0.002})
```

### snap

```
object:snap(step, {turn=0}) -> object
```

Moves the position of the object to the next point of a grid, relative to the parent.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `step` | {x, y, z} or number | required | distance of the grid lines on each axis, 0 leaves an axis as it is |
| `turn` | number | `0` | also turn it to the next multiple of these degrees |

```lua
local part = box("part", 1):move({1.9, 0, 0.3}):rotate({0, 85, 0}):snap(0.5, {turn = 90})
print(part:position(), part:rotation())
```

### closest

```
selection:closest(point) -> {face, point, normal, distance}
```

Finds the place on the selected faces that is closest to a point. The face is a selection.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `point` | {x, y, z} | required | any point in scene coordinates |

```lua
local ball = sphere("ball", {r = 1})
local hit = ball:faces():closest({3, 2, 0})
print(hit.point, hit.normal)
```

### distribute

```
distribute(objects, axis, {[gap], [from], [to]}) -> number
```

Puts objects of any size in a row with equal gaps, and returns the gap.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `objects` | object or list of objects | required | objects in their order |
| `axis` | "x" or "y" or "z" | required | axis of the scene |
| `gap` | number |  | distance between two of them, without it they fill the space |
| `from` | number |  | where the first one starts, its place now if missing |
| `to` | number |  | where the last one ends, its place now if missing |

```lua
local books = {}
for i, w in {0.03, 0.05, 0.02, 0.04} do books[i] = box("book" .. i, {w, 0.24, 0.17}) end
distribute(books, "x", {gap = 0.001})
print(distribute({box("a", 1), box("b", 2), box("c", 1)}, "z", {from = -4, to = 4}))
```

### layout

```
layout(name, rows, modules, {cell, keep=false, linked=false, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Builds something from modules on a grid, for example rooms from parts of walls, and returns a group with the copies. Its middle is at the position. The position of a module comes to the middle of its cell, only its height is kept, so put a part that belongs at the edge of its cell into a group.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `rows` | list of texts | required | a plan as seen from above, the first row is at the back. Each letter is a cell, spaces and dots are empty |
| `modules` | table of objects by letter | required | the object for each letter, or {object, degrees} to turn it around Y |
| `cell` | {x, z} or number | required | size of a cell |
| `keep` | true or false | `false` | whether the originals stay where they are, otherwise they become the first copies |
| `linked` | true or false | `false` | make instances, as object:instance does |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local wall = box("wall", {2, 2.5, 0.2, anchor = "bottom"})
local door = wall:duplicate("door")
door:subtract(box("hole", {0.9, 2, 1, anchor = "bottom"}))
local post = box("post", {0.2, 2.5, 0.2, anchor = "bottom"})
local corner = group("corner", {post, box("a", {1, 2.5, 0.2, at = {0.5, 1.25, 0}}), box("b", {0.2, 2.5, 1, at = {0, 1.25, 0.5}})})
layout("room", {
  "r--7",
  "|  |",
  "L-DJ",
}, {["-"] = wall, ["|"] = {wall, 90}, D = door, r = corner, L = {corner, 90}, J = {corner, 180}, ["7"] = {corner, 270}}, {cell = 2})
```

## curves

Flat plates with holes, pipes, turned parts and smooth bodies, made from outlines. An outline is a list of {x, y} points, made by hand in a loop or by circle, rect and fillet, with x to the right and y up as seen from the front. Points along a path are relative to the position of the object.

```lua
-- A flat plate with holes, a pipe with round bends, a turned knob and a grip between two outlines
local holes = {circle(0.004, {at = {-0.03, 0}}), circle(0.004, {at = {0.03, 0}})}
shape("flange", rect({0.08, 0.03}, {r = 0.01}), {depth = 0.004, holes = holes})
pipe("tube", {{0, 0, 0}, {0, 0, 0.1}, {0, 0.08, 0.1}}, {r = 0.01, wall = 0.001})
local line = {{0, 0}, {0.01, 0}, {0.006, 0.01}, {0.015, 0.02}, {0, 0.025}}
lathe("knob", fillet(line, 0.003, {closed = false}), {at = {0, 0.075, 0.1}})
loft("grip", {{rect(0.02), at = {0.1, 0, 0}}, {circle(0.006), at = {0.1, 0, 0.08}}})
```

### circle

```
circle(r, {seg=24, at={0, 0}}) -> outline
```

Returns the outline of a circle.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `r` | number | required | radius |
| `seg` | whole number | `24` | number of points |
| `at` | {x, y} | `{0, 0}` | position of the middle |

```lua
shape("washer", circle(0.01), {depth = 0.002, holes = circle(0.005)})
```

### rect

```
rect(size, {r=0, steps=4, at={0, 0}}) -> outline
```

Returns the outline of a rectangle, with round corners if wanted.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `size` | {x, y} or number | required | width and height |
| `r` | number | `0` | radius of the corners |
| `steps` | whole number | `4` | number of segments of a round corner of 90 degrees |
| `at` | {x, y} | `{0, 0}` | position of the middle |

```lua
shape("phone", rect({0.07, 0.15}, {r = 0.01}), {depth = 0.008})
```

### fillet

```
fillet(outline, r, {steps=4, closed=true}) -> outline
```

Returns an outline with round corners. A radius that does not fit is reduced, with a warning.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `outline` | list of {x, y} | required | points of the line |
| `r` | number or list of numbers | required | radius of all corners, or a list with one for each point, 0 keeps it sharp |
| `steps` | whole number | `4` | number of segments of a round corner of 90 degrees |
| `closed` | true or false | `true` | false for a line with two ends, as for lathe |

```lua
local corner = {{0, 0}, {0.1, 0}, {0.1, 0.02}, {0.02, 0.02}, {0.02, 0.08}, {0, 0.08}}
shape("angle", fillet(corner, {0, 0, 0.004, 0.01, 0.004, 0}), {depth = 0.05})
```

### shape

```
shape(name, outline, {depth, [holes], at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a plate from an outline, with the face tags front (+Z), back, side and hole. It stands upright, rot = {-90, 0, 0} lays it down with the front up.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `outline` | list of {x, y} | required | points around the shape in any direction, the last one is connected with the first |
| `depth` | number | required | thickness along Z, 0 for a flat face that looks to the front |
| `holes` | list of outlines, each a list of {x, y} |  | one or several outlines of holes, their walls are tagged hole |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
local holes = {circle(0.008, {at = {-0.03, 0}}), circle(0.008, {at = {0.03, 0}}), rect(0.02)}
local plate = shape("plate", rect({0.1, 0.04}, {r = 0.01}), {depth = 0.005, holes = holes})
plate:edges({sharp = 30}):bevel(0.0005)
```

### sweep

```
sweep(name, outline, points, {bend=0, smooth=false, steps=6, closed=false, twist=0, scale=1, [holes], caps=true, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Moves an outline along a path, for rails, frames, mouldings and cables. Its faces are tagged side, start and end. The outline keeps y up where the path is not steep, and x points to the left along the path.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `outline` | list of {x, y} | required | points around the shape in any direction, the last one is connected with the first |
| `points` | list of {x, y, z} | required | path of the middle |
| `bend` | number | `0` | radius of the bends at the points, 0 for sharp corners |
| `smooth` | true or false | `false` | a smooth curve through the points instead of straight lines |
| `steps` | whole number | `6` | number of segments in a bend of 90 degrees, or from point to point if it is smooth |
| `closed` | true or false | `false` | whether the line returns to its first point |
| `twist` | number | `0` | turn from the start to the end in degrees |
| `scale` | number | `1` | size at the end compared with the start, 0 for a tip |
| `holes` | list of outlines, each a list of {x, y} |  | one or several outlines of holes, their walls are tagged hole |
| `caps` | true or false | `true` | whether the ends are closed |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local path = {{0, 0.9, 0}, {1.5, 0.9, 0}, {2.5, 0.3, 0}, {2.5, 0.3, 1}}
sweep("handrail", rect({0.04, 0.06}, {r = 0.015}), path, {bend = 0.15})
local frame = {{-0.3, -0.2, 0}, {0.3, -0.2, 0}, {0.3, 0.2, 0}, {-0.3, 0.2, 0}}
sweep("frame", rect({0.02, 0.04}), frame, {closed = true, at = {0, 2, 0}})
```

### pipe

```
pipe(name, points, {r, [wall], seg=16, [bend], smooth=false, steps=6, closed=false, caps=true, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a round pipe, rod or hose along a path, with the face tags side, start and end, and inside if it has a wall. With eight segments or more it looks round.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `points` | list of {x, y, z} | required | path of the middle |
| `r` | number | required | outer radius |
| `wall` | number |  | thickness of the wall, without it the pipe is solid |
| `seg` | whole number | `16` | number of segments around the pipe |
| `bend` | number |  | radius of the bends at the points, 3 * r if missing, 0 for sharp corners |
| `smooth` | true or false | `false` | a smooth curve through the points instead of straight lines |
| `steps` | whole number | `6` | number of segments in a bend of 90 degrees, or from point to point if it is smooth |
| `closed` | true or false | `false` | whether the line returns to its first point |
| `caps` | true or false | `true` | whether the ends are closed |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
pipe("exhaust", {{0, 0, 0}, {0, 0, -1}, {0.3, 0, -1.2}, {0.3, 0.5, -1.2}}, {r = 0.03, wall = 0.002})
pipe("hose", {{1, 0, 0}, {1.2, 0.3, 0}, {1.5, 0.1, 0.3}, {1.8, 0.4, 0}}, {r = 0.01, smooth = true})
```

### lathe

```
lathe(name, outline, {seg=32, smooth=false, steps=6, closed=false, angle=360, caps=true, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Turns an outline around the Y axis, for bottles, wheels, knobs and columns. Faces that look straight up or down are tagged top and bottom, all others side. Less than a full turn has the ends start and end.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `outline` | list of {x, y} | required | line of {distance from the axis, height}, usually from the bottom to the top |
| `seg` | whole number | `32` | number of segments of a full turn |
| `smooth` | true or false | `false` | a smooth curve through the points instead of straight lines |
| `steps` | whole number | `6` | number of segments in a bend of 90 degrees, or from point to point if it is smooth |
| `closed` | true or false | `false` | whether the line returns to its first point |
| `angle` | number | `360` | degrees from the front (+Z) towards +X |
| `caps` | true or false | `true` | whether the ends of the line are closed towards the axis, false for an open surface |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
lathe("knob", fillet({{0, 0}, {0.015, 0}, {0.015, 0.01}, {0.022, 0.02}, {0, 0.02}}, 0.003, {closed = false}))
local vase = lathe("vase", {{0.05, 0}, {0.09, 0.1}, {0.04, 0.22}, {0.05, 0.26}}, {smooth = true, at = {0.3, 0, 0}})
vase:faces("top"):delete()
vase:solidify(0.004)
lathe("seal", circle(0.01, {at = {0.1, 0}}), {closed = true, at = {0.6, 0, 0}})
```

### loft

```
loft(name, sections, {smooth=false, steps=6, caps=true, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Connects outlines with each other, for hulls, ducts, handles and blades. Its faces are tagged side, start and end. An outline with a single point makes a tip.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `sections` | list of {outline, at = {x, y, z}, rot = {x, y, z}} | required | outlines in their order with their positions, which look to +Z unless they are turned, and may have different numbers of points |
| `smooth` | true or false | `false` | a smooth surface through the sections instead of straight lines |
| `steps` | whole number | `6` | number of segments from section to section if it is smooth |
| `caps` | true or false | `true` | whether the ends are closed |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
loft("duct", {{rect({0.4, 0.3}), at = {0, 0, 0}}, {circle(0.12), at = {0, 0.1, 0.5}}})
loft("hull", {
  {{{0, 0}}, at = {1, 0.1, 1.5}},
  {rect({0.4, 0.3}, {r = 0.1}), at = {1, 0, 0.8}},
  {rect({0.6, 0.4}, {r = 0.15}), at = {1, 0, -0.5}},
}, {smooth = true})
```

### extrude_along

```
selection:extrude_along(points, {twist=0, scale=1}) -> selection, walls
```

Extrudes faces along a line, for handles, pipes and horns. The faces turn with the line. Returns the faces at the end and the walls.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `points` | list of {x, y, z} | required | scene coordinates that the centre of the faces moves through |
| `twist` | number | `0` | turn from the start to the end in degrees |
| `scale` | number | `1` | size at the end compared with the start |

```lua
local pot = box("pot", {0.3, 0.2, 0.3, seg = 3})
local side = pot:faces("right", {near = {0.15, 0, 0}})
local from = side:center()
side:extrude_along({from + vec(0.08, 0, 0), from + vec(0.1, 0.05, 0)}, {scale = 0.8})
```

## smooth

Round bodies made from coarse meshes, and which edges look hard. For a round body, build a simple shape from quads, add creases or supports to the edges that shall stay tight, and subdivide at the end.

```lua
local soap = box("soap", {0.09, 0.03, 0.06})
-- Edges with a support or a crease stay tight, all others become round
soap:faces("bottom"):outline():crease(0.6)
soap:faces("top"):inset(0.012):extrude(-0.004):outline():support(0.002)
soap:subdivide(3)
```

### subdivide

```
object:subdivide([levels], {smooth=true}) -> object
```

Divides all faces into quads and rounds the surface (Catmull-Clark). It shrinks at corners. Open borders become smooth lines.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `levels` | whole number | `1` | how often, each time there are four times as many faces. 2 is usually enough |
| `smooth` | true or false | `true` | false keeps the shape and only adds faces |

```lua
local cushion = box("cushion", {0.5, 0.15, 0.5, seg = {3, 1, 3}})
cushion:subdivide(2)
```

### crease

```
selection:crease([value]) -> selection
```

Sets how much edges resist a later subdivide. It adds no faces.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `value` | number | `1` | from 0 for round to 1 for sharp, 0.5 is a narrow rounding |

```lua
local knob = cylinder("knob", {r = 0.02, h = 0.02, seg = 8})
knob:faces("bottom"):edges():crease()
knob:faces("top"):edges():crease(0.5)
knob:subdivide(3)
```

### support

```
selection:support(width) -> selection
```

Adds edges on both sides of the selected ones, so that they get a narrow rounding with a later subdivide. The shape and the tags stay the same. Support all edges that meet at a corner in one call. Returns the new faces.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `width` | number | required | distance of the new edges from the old ones, about the radius of the rounding |

```lua
local case = box("case", {0.3, 0.1, 0.2})
case:faces("top"):inset(0.02):extrude(-0.02)
case:edges({sharp = 30}):support(0.005)
case:subdivide(2)
```

### shade

```
object:shade(angle) -> object
```

Sets which edges look smooth, without changing the shape. Use it for round parts with few segments and for a faceted look.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `angle` | number | required | largest angle between two faces in degrees at which the edge between them looks smooth. It is 30 for new objects, 0 shows every face flat, 180 nothing hard |

```lua
cylinder("rod", {r = 0.01, h = 0.5, seg = 8}):shade(50)
sphere("gem", {r = 0.1, seg = 8, rings = 5, at = {0.3, 0, 0}}):shade(0)
```

### shade

```
selection:shade(look) -> selection
```

Lets edges, or all edges of faces, look hard or smooth whatever their angle is.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `look` | "hard" or "smooth" or "auto" | required | auto lets the angle decide again |

```lua
local dome = sphere("dome", {r = 0.2, seg = 16, rings = 8})
dome:edges({y = {-0.01, 0.01}}):shade("hard")
```

## parts

Ready-made details, groove makes panel lines. All of them are scripts: ask for bolt.luau or another name to read it as a start for your own version.

```lua
local unit = box("unit", {0.5, 0.3, 0.3, at = {0, 0.15, 0}})
unit:faces("right"):vent(7, {border = 0.05, depth = 0.01, slanted = true})
unit:cut({-0.1, 0, 0}, {1, 0, 0}):groove(0.004, 0.004)
unit:edges({sharp = 30}):bevel(0.0015)
handle("grip", {w = 0.12, h = 0.035, r = 0.005, foot = 0.01, at = {0.08, 0.05, 0.15}, rot = {90, 0, 0}, parent = unit})
bolt("bolt1", {r = 0.004, head = "socket", at = {0.22, 0.3, 0.12}}):array(2, {0, 0, -0.24})
```

### bolt

```
bolt(name, {r, h=0, head="hex", thread=false, [pitch], seg=16, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a bolt whose head sits on the position and looks up, with the face tags head, shaft, tip and drive.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `r` | number | required | radius of the shaft, 0.004 for M8. The head is 1.6 to 1.9 times as wide |
| `h` | number | `0` | length below the head, 0 for a head alone, which is enough where the shaft is hidden |
| `head` | "hex" or "socket" or "round" or "flat" | `"hex"` | hexagonal, cylindrical, domed or countersunk, which ends at the surface |
| `thread` | true or false | `false` | whether the shaft has a real thread, which needs many faces |
| `pitch` | number |  | distance from one turn of the thread to the next, 0.3 * r if missing |
| `seg` | whole number | `16` | number of segments around the axis |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local lid = cylinder("lid", {r = 0.1, h = 0.01})
bolt("bolt1", {r = 0.004, head = "socket", at = {0.08, 0.005, 0}, parent = lid}):array_around(8)
bolt("screw", {r = 0.004, h = 0.03, thread = true, at = {0.2, 0, 0}})
```

### gear

```
gear(name, {teeth, r, h, bore=0, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a spur gear around the Y axis with the face tags teeth, top, bottom and hole. Gears fit if r / teeth is the same for both and their distance is the sum of both r. The first tooth points to +Z, so turn the other gear by 180 / teeth if it has an even number of teeth and stands in this direction.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `teeth` | whole number | required | number of teeth |
| `r` | number | required | radius at the middle of the teeth, where two gears touch |
| `h` | number | required | thickness |
| `bore` | number | `0` | radius of the hole for the axle |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
gear("drive", {teeth = 12, r = 0.03, h = 0.01, bore = 0.006})
local wheel = gear("wheel", {teeth = 36, r = 0.09, h = 0.01, bore = 0.01, at = {0, 0, 0.12}, rot = {0, 5, 0}})
wheel:edges({sharp = 50}):bevel(0.0004)
```

### thread

```
thread(name, {r, h, [pitch], seg=24, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor="center"}) -> object
```

Creates a threaded rod along Y with the face tags thread, top and bottom. Subtract a slightly larger one for the thread of a nut or bottle cap.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `r` | number | required | outer radius |
| `h` | number | required | height |
| `pitch` | number |  | distance from one turn of the thread to the next, 0.3 * r if missing |
| `seg` | whole number | `24` | number of segments around the axis |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |
| `anchor` | "center" or "bottom" or "top" | `"center"` | part of the shape that is placed at the position |

```lua
thread("rod", {r = 0.004, h = 0.04})
local nut = prism("nut", {n = 6, r = 0.0075, h = 0.0065})
nut:subtract(thread("tap", {r = 0.0042, h = 0.02, pitch = 0.0012}))
```

### handle

```
handle(name, {w, h, r, [bend], foot=0, flat=false, seg=12, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a U-shaped handle that stands on the position and points up, with the face tags grip, foot and bottom. rot = {90, 0, 0} puts it on a front side.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `w` | number | required | distance between the feet, along X |
| `h` | number | required | how far the grip is away from the surface |
| `r` | number | required | radius of the bar |
| `bend` | number |  | radius of the corners |
| `foot` | number | `0` | radius of round plates at the ends, 0 for none |
| `flat` | true or false | `false` | a flat bar instead of a round one |
| `seg` | whole number | `12` | number of segments around the axis |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local door = box("door", {0.6, 0.8, 0.03})
handle("pull", {w = 0.16, h = 0.04, r = 0.006, foot = 0.012, at = {0, 0.3, 0.015}, rot = {90, 0, 0}, parent = door})
```

### cable

```
cable(name, points, {r, sag=0.1, steps=10, seg=8, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a cable, rope or chain line that hangs from point to point, with the face tags side, start and end.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `points` | list of {x, y, z} | required | where it is fastened, relative to the position of the object |
| `r` | number | required | radius |
| `sag` | number | `0.1` | how far it hangs down between two points, as a part of their distance |
| `steps` | whole number | `10` | number of segments from point to point |
| `seg` | whole number | `8` | number of segments around the axis |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
cable("wire", {{0, 3, 0}, {4, 3, 0}, {8, 3.5, 1}}, {r = 0.01, sag = 0.08})
```

### vent

```
selection:vent(count, {depth, border, bar=0.6, slanted=false, upright=false}) -> selection
```

Cuts a row of slots into each selected flat face, for vents and grilles. Returns the floors of the slots, tagged vent.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `count` | whole number | required | number of slots in each face |
| `depth` | number | required | depth of the slots |
| `border` | number | required | distance of the slots from the edge of the face |
| `bar` | number | `0.6` | width of the bars between the slots, as a part of the width of a slot |
| `slanted` | true or false | `false` | slots with a slanted floor, as between the blades of a louver |
| `upright` | true or false | `false` | slots from the bottom to the top instead of from side to side |

```lua
local case = box("case", {0.4, 0.3, 0.2})
case:faces("front"):vent(8, {border = 0.03, depth = 0.01, slanted = true})
case:faces("right"):vent(5, {border = 0.04, depth = 0.01, upright = true})
```

### groove

```
selection:groove(width, depth) -> selection
```

Cuts a groove along edges of a closed object, for panel lines and seams. Create the edges with cut or loop_cut first, and cut all grooves before you bevel. Returns the new faces, tagged groove.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `width` | number | required | width of the groove |
| `depth` | number | required | depth of the groove |

```lua
local hull = box("hull", {2, 1, 1})
hull:cut({0.3, 0, 0}, {1, 0, 0}):groove(0.01, 0.008)
hull:faces("front"):cut({0, 0.2, 0}, {0, 1, 0}):groove(0.01, 0.008)
```

## building

Houses and other buildings. A plan is a list of {x, z} points as seen from above, relative to the position of the object. Windows and doors cut their opening into a wall themselves. The source can be read like that of the parts.

```lua
local plan = {{-3, -2}, {3, -2}, {3, 2}, {-3, 2}}
floor("ground", plan)
local house = wall("house", plan, {closed = true})
door("entry", {1, 2.1}, {wall = house, at = {-1, 0, 2}, trim = 0.08})
window("window1", {1.2, 1.3}, {wall = house, at = {1.5, 0.9, 2}, panes = {2, 2}})
roof("roof", {6.24, 4.24}, {at = {0, 2.7, 0}, courses = 0.3})
```

### wall

```
wall(name, points, {h=2.7, depth=0.24, closed=false, line="center", at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a wall along a line with clean corners and the face tags outside, inside, top, bottom and end. An open wall has its outside on the right as seen along the line, which is the front if it goes to +X.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `points` | list of {x, z} | required | plan of the line |
| `h` | number | `2.7` | height |
| `depth` | number | `0.24` | thickness |
| `closed` | true or false | `false` | whether the line returns to its first point |
| `line` | "center" or "outside" or "inside" | `"center"` | which part of the wall the points describe |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local house = wall("house", {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}, {closed = true})
wall("partition", {{1, -2.88}, {1, 0.5}, {3.88, 0.5}}, {depth = 0.1})
door("entry", {1, 2.1}, {wall = house, at = {0, 0, 3}})
window("window1", {1.2, 1.3}, {wall = house, at = {2.5, 0.9, 3}, panes = {2, 2}})
```

### opening

```
object:opening(size, {at, form="flat", [rise]}) -> selection, {at, rot, depth}
```

Cuts a hole through a wall or another closed object, wherever its closest upright side is. Returns the faces inside of it, tagged reveal, and the place for something that is put there: the bottom middle on the outside, the rotation and the thickness of the wall.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `size` | {x, y} or number | required | width and height |
| `at` | {x, y, z} | required | bottom middle in scene coordinates, which only has to be near the wall |
| `form` | "flat" or "arch" or "pointed" or "circle" | `"flat"` | flat or arched at the top, or round all over |
| `rise` | number |  | height of the arch alone, half a circle if missing, less for a flatter one |

```lua
local w = wall("w", {{0, 0}, {5, 0}, {5, -4}})
w:opening({1.4, 2.2}, {at = {1.5, 0, 0}, form = "arch"})
local faces, place = w:opening(0.8, {at = {5, 1.4, -2}, form = "circle"})
box("shelf", {0.8, 0.03, 0.4, at = place.at, rot = place.rot})
```

### archway

```
archway(size, {form="arch", [rise], grow=0, steps=8}) -> outline
```

Returns the outline of an opening with an arch that stands on {0, 0}, for shape and sweep.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `size` | {x, y} or number | required | width and height |
| `form` | "flat" or "arch" or "pointed" or "circle" | `"arch"` | flat or arched at the top, or round all over |
| `rise` | number |  | height of the arch alone, half a circle if missing, less for a flatter one |
| `grow` | number | `0` | makes it larger by this distance on all sides, for frames around it |
| `steps` | whole number | `8` | number of segments of a quarter circle |

```lua
local hole = archway({1, 2}, {form = "pointed"})
shape("frame", archway({1, 2}, {form = "pointed", grow = 0.1}), {depth = 0.1, holes = hole})
```

### window

```
window(name, size, {[wall], at={0, 0, 0}, rot={0, 0, 0}, [parent], form="flat", [rise], panes=1, frame=0.06, bar=0.03, depth=0.07, [inset], sill=0.05, trim=0, glass=true}) -> object
```

Creates a window with the face tags frame, glass, sill and trim. With a wall, it cuts the opening and finds its place in it.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, y} or number | required | width and height |
| `wall` | object or its name |  | wall or other closed object that gets the opening and becomes the parent. Then at is the place in the scene, which only has to be near the wall, and rot is not used |
| `at` | {x, y, z} | `{0, 0, 0}` | bottom middle on the outside of the wall, relative to the parent if there is no wall |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z, the outside is at the front (+Z) |
| `parent` | object or its name |  | object this one moves with |
| `form` | "flat" or "arch" or "pointed" or "circle" | `"flat"` | flat or arched at the top, or round all over |
| `rise` | number |  | height of the arch alone, half a circle if missing, less for a flatter one |
| `panes` | whole number or {x, z} | `1` | number of panes side by side and one above the other |
| `frame` | number | `0.06` | width of the frame |
| `bar` | number | `0.03` | width of the bars between the panes |
| `depth` | number | `0.07` | depth of the frame |
| `inset` | number |  | distance of the frame from the outside of the wall, in the middle of the wall if missing |
| `sill` | number | `0.05` | how far the board below it sticks out of the wall, 0 for none |
| `trim` | number | `0` | width of a casing on the wall around it, 0 for none |
| `glass` | true or false | `true` | whether it has glass |

```lua
local w = wall("w", {{-3, 0}, {3, 0}})
window("window1", {1, 1.3}, {wall = w, at = {-1.5, 0.9, 0}, panes = {2, 3}, trim = 0.08})
window("window2", {1.2, 1.8}, {wall = w, at = {0.5, 0.6, 0}, form = "arch", panes = {2, 4}})
window("window3", 0.6, {wall = w, at = {2.2, 1.5, 0}, form = "circle"})
```

### door

```
door(name, size, {[wall], at={0, 0, 0}, rot={0, 0, 0}, [parent], form="flat", [rise], style="panels", panels=2, leaves=1, hinge="left", open=0, handle="lever", frame=0.05, depth=0.1, leaf=0.04, [inset], trim=0}) -> object
```

Creates a door frame with one or two leaves below it, which are objects with their position at the hinge, for example entry_leaf of entry. Turn them around Y to open the door later. The face tags are frame, trim, leaf, panel, glass, ledge and handle.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, y} or number | required | width and height |
| `wall` | object or its name |  | wall or other closed object that gets the opening and becomes the parent. Then at is the place in the scene, which only has to be near the wall, and rot is not used |
| `at` | {x, y, z} | `{0, 0, 0}` | bottom middle on the outside of the wall, relative to the parent if there is no wall |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z, the outside is at the front (+Z) |
| `parent` | object or its name |  | object this one moves with |
| `form` | "flat" or "arch" or "pointed" | `"flat"` | how it ends at the top |
| `rise` | number |  | height of the arch alone, half a circle if missing, less for a flatter one |
| `style` | "panels" or "plain" or "glass" or "planks" | `"panels"` | what the leaf looks like |
| `panels` | whole number or {x, z} | `2` | number of panels or panes side by side and one above the other |
| `leaves` | whole number | `1` | 1 or 2 |
| `hinge` | "left" or "right" | `"left"` | side of the hinge as seen from outside, for a single leaf |
| `open` | number | `0` | how far it is open in degrees, negative to the outside |
| `handle` | "lever" or "knob" or "none" | `"lever"` | handles on both sides |
| `frame` | number | `0.05` | width of the frame |
| `depth` | number | `0.1` | depth of the frame |
| `leaf` | number | `0.04` | thickness of the leaf |
| `inset` | number |  | distance of the frame from the outside of the wall, flush with the inside if missing |
| `trim` | number | `0` | width of a casing on the wall around it, 0 for none |

```lua
local w = wall("w", {{-3, 0}, {3, 0}})
door("entry", {1, 2.1}, {wall = w, at = {-1.5, 0, 0}, trim = 0.08, open = 30})
door("gate", {1.8, 2.3}, {wall = w, at = {1, 0, 0}, form = "arch", style = "planks", leaves = 2})
```

### floor

```
floor(name, points, {h=0.2, [holes], at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a floor, ceiling or platform whose top is at the height of its position, with the face tags top, bottom, side and hole.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `points` | list of {x, z} | required | plan of the line |
| `h` | number | `0.2` | thickness |
| `holes` | list of lists of {x, z} |  | one or several plans of holes, for stairs and shafts |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local plan = {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}
floor("ground", plan)
floor("upper", plan, {at = {0, 2.9, 0}, holes = {{1, -2}, {3.5, -2}, {3.5, -1}, {1, -1}}})
```

### stairs

```
stairs(name, {h, w=1, kind="solid", turn=0, going=0.28, [steps], railing="none", style="bars", at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates stairs that start at the position and lead to the back (-Z), with the face tags tread, riser, side, bottom, landing and stringer, and those of a railing.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `h` | number | required | height of the floor they lead to |
| `w` | number | `1` | width |
| `kind` | "solid" or "slab" or "open" | `"solid"` | filled down to the ground, with a sloped underside, or boards with air between them |
| `turn` | number | `0` | 90 or 180 for a landing in the middle and a turn to the left, negative to the right |
| `going` | number | `0.28` | depth of a step |
| `steps` | whole number |  | how often one steps up, about every 0.175 if missing. The last step is the floor they lead to |
| `railing` | "none" or "left" or "right" or "both" | `"none"` | sides with a railing, as seen on the way up |
| `style` | "bars" or "rails" or "glass" or "pickets" | `"bars"` | style of the railing |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
stairs("steps", {h = 0.5, w = 2})
stairs("flight", {h = 2.9, kind = "slab", turn = 90, railing = "both", at = {3, 0, 0}})
```

### spiral_stairs

```
spiral_stairs(name, {h, r=0.9, pole=0.08, turn=360, [steps], railing=true, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a spiral staircase around the Y axis, with the face tags pole, tread, side, bar and rail.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `h` | number | required | height of the floor they lead to |
| `r` | number | `0.9` | outer radius |
| `pole` | number | `0.08` | radius of the pole |
| `turn` | number | `360` | degrees from the bottom to the top, from the front (+Z) towards +X |
| `steps` | whole number |  | how often one steps up, about every 0.19 if missing |
| `railing` | true or false | `true` | whether it has a railing |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
spiral_stairs("spiral", {h = 2.9, turn = 300})
```

### railing

```
railing(name, points, {h=0.9, style="bars", gap=0.12, every=1.5, r=0.02, closed=false, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a railing or fence along a line, which may also go up, with the face tags post, rail, bar, glass and picket.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `points` | list of {x, z} | required | {x, z}, or {x, y, z} on a slope or on steps, each gets a post |
| `h` | number | `0.9` | height |
| `style` | "bars" or "rails" or "glass" or "pickets" | `"bars"` | what is between the posts, pickets make a garden fence |
| `gap` | number | `0.12` | distance from one bar or picket to the next |
| `every` | number | `1.5` | largest distance between two posts |
| `r` | number | `0.02` | half the thickness of the posts |
| `closed` | true or false | `false` | whether the line returns to its first point |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
railing("balcony", {{0, 3, 0}, {0, 3, 1.2}, {3, 3, 1.2}, {3, 3, 0}}, {style = "glass"})
railing("fence", {{-5, 0, 3}, {5, 0, 3}}, {style = "pickets", h = 1, every = 2, r = 0.04})
```

### roof

```
roof(name, size, {kind="gable", pitch=35, [ridge], h=0.2, [overhang], verge=0.2, gable=0.24, courses=0, steep=65, [share], at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a roof whose position is in the middle at the height of the upper edge of the walls. Its face tags are roof, soffit, eave and verge. The walls in the gables are objects below it, for example roof_gable1 of roof at the front or right end, and can get windows.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, y} or number | required | width (X) and depth (Z) of the house, measured on the outside of its walls |
| `kind` | "gable" or "hip" or "shed" or "gambrel" or "mansard" | `"gable"` | two slopes, four slopes, one slope that is low at the front, or two or four slopes that are steep in their lower part |
| `pitch` | number | `35` | slope in degrees |
| `ridge` | "x" or "z" |  | direction of the ridge, along the longer side if missing |
| `h` | number | `0.2` | thickness |
| `overhang` | number |  | how far it reaches beyond the walls at the eaves, 0.4 if missing, or 0.15 for steep ones |
| `verge` | number | `0.2` | the same at the gables |
| `gable` | number | `0.24` | thickness of the walls that close the gables, 0 for none |
| `courses` | number | `0` | height of a row of tiles or shingles, which overlap, 0 for a smooth roof |
| `steep` | number | `65` | slope of the lower part of gambrel and mansard roofs |
| `share` | number |  | how much of the way to the ridge the lower part covers, from 0 to 1 |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local plan = {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}
wall("walls", plan, {closed = true, line = "outside"})
roof("roof", {8, 6}, {at = {0, 2.7, 0}, courses = 0.3})
window("attic", 0.8, {wall = "roof_gable1", at = {4, 3.2, 0}, form = "circle"})
```

### arch

```
arch(name, size, {depth=0.4, ring=0.3, form="arch", [rise], stones=0, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates an arch around an opening of this size that stands on the position, for gates, arcades and bridges. Its face tags are front, back and side, or stone, key and pier.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, y} or number | required | width and height |
| `depth` | number | `0.4` | depth along Z |
| `ring` | number | `0.3` | width of the stones |
| `form` | "arch" or "pointed" | `"arch"` | round or pointed |
| `rise` | number |  | height of the arch alone, half a circle if missing, less for a flatter one |
| `stones` | whole number | `0` | number of single stones in the arch, an odd number has a larger one at the top, 0 for one smooth piece |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
arch("gate", {2.4, 3}, {stones = 13})
arch("arcade1", {1.6, 2.6}, {ring = 0.2, at = {4, 0, 0}}):array(4, {1.8, 0, 0})
```

### column

```
column(name, {h, r, [r2], flutes=0, square=false, base=true, capital=true, seg=32, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a column that stands on the position, with the face tags base, shaft and capital.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `h` | number | required | height with base and capital |
| `r` | number | required | radius of the shaft at the bottom |
| `r2` | number |  | radius at the top, a little less than r if missing |
| `flutes` | whole number | `0` | number of grooves along the shaft, 20 to 24 are usual |
| `square` | true or false | `false` | a square pillar instead of a round one |
| `base` | true or false | `true` | whether it has a base |
| `capital` | true or false | `true` | whether it has a capital |
| `seg` | whole number | `32` | number of segments around the axis |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
column("column1", {h = 3, r = 0.18, flutes = 20}):array(4, {1.5, 0, 0})
column("pillar", {h = 3, r = 0.2, square = true, at = {0, 0, 3}})
```

### moulding

```
moulding(name, points, {profile="cornice", w=0.08, h=0.1, side="outside", offset=0, closed=false, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a cornice, skirting board or string course along a wall, with clean corners and the face tag moulding. Its lower edge is at the height of the position.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `points` | list of {x, z} | required | plan of the line |
| `profile` | "cornice" or "skirting" or "round" or "steps" | `"cornice"` | its shape, use sweep for one of your own |
| `w` | number | `0.08` | how far it sticks out |
| `h` | number | `0.1` | height |
| `side` | "outside" or "inside" | `"outside"` | side of the line that it is on, which is the same as for wall |
| `offset` | number | `0` | distance from the line, half the thickness of a wall on the same line |
| `closed` | true or false | `false` | whether the line returns to its first point |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
local plan = {{-2, -1.5}, {2, -1.5}, {2, 1.5}, {-2, 1.5}}
wall("walls", plan, {closed = true})
moulding("cornice", plan, {closed = true, offset = 0.12, w = 0.2, h = 0.25, at = {0, 2.45, 0}})
moulding("skirting", plan, {closed = true, offset = 0.12, side = "inside", profile = "skirting", w = 0.015})
```

## landscape

Terrain, rocks, and things spread at random. The same seed always gives the same result. Make the ground level first, then build, put things on it with place_on, and spread plants and stones last.

```lua
local land = terrain("land", 30, {h = 3})
land:level({{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}, {y = 0})
local hut = box("hut", {6, 3, 4, anchor = "bottom"})
local path = land:level({{0, 3}, {2, 8}, {0, 15}}, {w = 1.5})
scatter("stones", rock("stone1", 0.5), land, {count = 30, tilt = 1, avoid = {hut, path}, linked = true})
```

### terrain

```
terrain(name, size, {h=2, kind="hills", [every], rough=0.4, seed=1, [form], [seg], base=1, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates ground with the face tags top, side and bottom. Its position is on the ground in the middle.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, z} or number | required | width (X) and depth (Z) |
| `h` | number | `2` | height from the lowest to the highest point |
| `kind` | "hills" or "mountains" | `"hills"` | round hills or sharp ridges |
| `every` | number |  | distance from one hill to the next, a third of the longer side if missing |
| `rough` | number | `0.4` | how strong the small bumps are, from 0 to 1 |
| `seed` | whole number | `1` | any number, each gives another result |
| `form` | function |  | function(x, z) that returns the height, instead of random hills |
| `seg` | whole number or {x, z} |  | number of faces along each side, 64 along the longer one if missing |
| `base` | number | `1` | how far the closed block below it reaches under the lowest point, 0 for the surface alone |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
terrain("land", 40, {h = 3, seed = 4})
terrain("crater", 20, {at = {40, 0, 0}, form = function(x, z)
  local r = math.sqrt(x * x + z * z)
  return 2 * math.exp(-(r - 5) ^ 2 / 4)
end})
```

### level

```
object:level(points, {[w], [y], blend=2}) -> selection
```

Makes the ground level below a building or along a road, and returns the faces there. The corners need not be at edges of the ground, but its faces should be smaller than the area.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `points` | list of {x, z} | required | corners of the area in scene coordinates, or the points of a line if there is a w |
| `w` | number |  | width of a strip along the line, for roads and paths. It follows the ground from point to point |
| `y` | number |  | height in the scene, the average of the area if missing |
| `blend` | number | `2` | width of the slope around it |

```lua
local land = terrain("land", 40, {h = 4})
local site = land:level({{-5, -4}, {5, -4}, {5, 4}, {-5, 4}})
box("house", {8, 3, 6}):place_on(land)
land:level({{0, 5}, {3, 11}, {1, 20}}, {w = 2}):tag("road")
```

### scatter

```
scatter(name, objects, on, {[count], [distance], seed=1, [scale], turn=360, tilt=0, slope=40, [avoid], offset=0, keep=false, linked=false}) -> object
```

Spreads copies over the ground and returns a group with them. Each one stands with its position on a random place, and so deep that its underside does not hang in the air. Without keep, the originals become copies too.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `objects` | object or list of objects | required | what is copied, chosen at random. One that is in the list twice comes twice as often |
| `on` | object, its name or a selection | required | the ground, or the faces of it that get something |
| `count` | whole number |  | number of copies, as many as possible if only the distance is given |
| `distance` | number |  | smallest distance between two positions, far enough that nothing overlaps if missing |
| `seed` | whole number | `1` | any number, each gives another result |
| `scale` | {from, to} |  | smallest and largest factor for the size, 1 if missing |
| `turn` | number | `360` | turn each one by up to these degrees around Y |
| `tilt` | number | `0` | how far they lean with the slope, 0 for trees to 1 for stones and grass |
| `slope` | number | `40` | steepest ground in degrees that gets something |
| `avoid` | object or selection, or a list of them |  | objects or faces, as of a road, that nothing may be above or below |
| `offset` | number | `0` | distance from the surface, negative to sink in |
| `keep` | true or false | `false` | whether the originals stay where they are, otherwise they become the first copies |
| `linked` | true or false | `false` | make instances, as object:instance does |

```lua
local land = terrain("land", 30)
local house = box("house", {6, 3, 5}):place_on(land)
local trunk = cylinder("trunk1", {r = 0.15, h = 1.2, anchor = "bottom"})
cone("crown", {r = 1, h = 3, at = {0, 1, 0}, anchor = "bottom", parent = trunk})
scatter("forest", trunk, land, {count = 30, scale = {0.7, 1.3}, avoid = house, linked = true})
scatter("stones", {rock("stone1", 0.4), rock("stone2", {0.5, 0.2, 0.3})}, land, {count = 20, tilt = 1, seed = 2})
```

### rock

```
rock(name, size, {seed=1, rough=0.4, detail=2, at={0, 0, 0}, rot={0, 0, 0}, [parent]}) -> object
```

Creates a rock that stands on the position, with the face tags rock and bottom.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the object |
| `size` | {x, y, z} or number | required | width, height and depth |
| `seed` | whole number | `1` | any number, each gives another result |
| `rough` | number | `0.4` | how uneven it is, from 0 to 1 |
| `detail` | whole number | `2` | 1 for 80 triangles, each step has four times as many |
| `at` | {x, y, z} | `{0, 0, 0}` | position, relative to the parent |
| `rot` | {x, y, z} | `{0, 0, 0}` | degrees around X, then Y, then Z |
| `parent` | object or its name |  | object this one moves with |

```lua
rock("boulder", {1.6, 1.1, 1.3}, {seed = 7})
rock("pebble", 0.2, {at = {1.5, 0, 0}, detail = 1}):shade(0)
```

## deform

Deform whole objects, or lay flat ones onto a surface. Bends need edges across: create the shape with seg or hseg, or add some with loop_cut. Build details for round bodies flat, wrap them, and then join or cut them with union or subtract.

### bend

```
object:bend(degrees, {[toward], center=false, axis="y", [range]}) -> object
```

Bends the object along one of its own axes. It needs enough edges across to become round.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `degrees` | number | required | angle between both ends |
| `toward` | {x, y, z} |  | own direction to which the upper end goes, +X if missing, +Y for the axis x |
| `center` | true or false | `false` | keep the middle in place instead of the lower end, so that both ends move |
| `axis` | "x" or "y" or "z" | `"y"` | own axis from the lower to the upper end |
| `range` | {from, to} |  | part of the length that changes its shape, {0, 1} if missing |

```lua
local pipe = cylinder("pipe", {r = 0.05, h = 1, seg = 16, hseg = 12})
pipe:bend(90)
box("arch", {0.2, 3, 0.4, seg = {1, 24, 1}}):bend(180, {toward = {0, 0, 1}})
```

### twist

```
object:twist(degrees, {axis="y", [range]}) -> object
```

Turns the upper end of the object around one of its own axes. It needs enough edges across to become round.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `degrees` | number | required | angle between both ends |
| `axis` | "x" or "y" or "z" | `"y"` | own axis from the lower to the upper end |
| `range` | {from, to} |  | part of the length that changes its shape, {0, 1} if missing |

```lua
box("bar", {0.05, 1, 0.05, seg = {1, 30, 1}}):twist(360, {range = {0.2, 0.8}})
```

### taper

```
object:taper(factor, {axis="y", [range]}) -> object
```

Makes the object thinner or thicker towards the upper end of one of its own axes.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `factor` | number | required | size of the upper end compared with now |
| `axis` | "x" or "y" or "z" | `"y"` | own axis from the lower to the upper end |
| `range` | {from, to} |  | part of the length that changes its shape, {0, 1} if missing |

```lua
box("leg", {0.06, 0.7, 0.06}):rotate({180, 0, 0}):taper(0.6)
```

### wrap

```
object:wrap(onto, {offset=0}) -> object
```

Lays a flat object onto the surface of another one, for vents, ribs and signs on round bodies. Place it in front of the surface, with its own +Z pointing away from it. Lengths along the surface stay the same, and the plane through its position comes to lie on the surface. Edges are added where the surface bends.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `onto` | object or its name | required | object with the surface |
| `offset` | number | `0` | distance from the surface, negative to sink in |

```lua
local tank = cylinder("tank", {r = 0.5, h = 1, seg = 64})
local vent = box("vent", {0.6, 0.3, 0.06, at = {0, 0, 1}})
vent:faces("front"):vent(5, {border = 0.03, depth = 0.02})
tank:union(vent:wrap(tank))
```

## modify

Repeat, join or thicken whole objects. Positions and axes are relative to the parent, as in object:move. Symmetric and repeated parts need to be built only once. Lists of copies can be given to subtract as cutters. With join, pieces that touch are connected. With linked, an edit of one copy changes all of them.

```lua
-- One half of a tray with a handle, then the other half. The walls get a thickness at the end
local tray = box("tray", {0.2, 0.05, 0.3, at = {0.1, 0.025, 0}})
tray:faces("top"):delete()
tray:faces("right"):inset(0.015):extrude(0.02)
tray:mirror("x")
tray:solidify(0.003)
-- Four feet in a circle, and a mirrored copy as a separate object
cylinder("foot1", {r = 0.01, h = 0.01, at = {0.15, -0.004, 0.1}}):array_around(4, {angle = 360})
box("clip", {0.02, 0.01, 0.04, at = {0.21, 0.05, 0}}):mirror("x", {name = "clip2"})
```

### mirror

```
object:mirror(side, {at=0, weld=0.0001, [name], linked=false}) -> object
```

Makes the object symmetric: one side replaces the other one, and both are joined at the plane. An object that is on one side only gets its other half. With a name, it creates a separate object for the other side instead.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `side` | "x" or "y" or "z" or "-x" or "-y" or "-z" | required | direction from the mirror plane to the side that is copied, "x" makes the left side like the right one |
| `at` | number | `0` | position of the plane on this axis |
| `weld` | number | `0.0001` | largest distance between vertices that become one where the parts of a mesh meet |
| `name` | text |  | leave the object as it is and create a mirrored copy of it and everything below it with this name |
| `linked` | true or false | `false` | make instances, as object:instance does |

```lua
local hull = box("hull", {0.5, 0.4, 2, at = {0.25, 0, 0}})
hull:faces("right"):inset(0.1):extrude(-0.05)
hull:mirror("x")
cylinder("wheel", {r = 0.2, h = 0.1, at = {0.6, -0.2, 0.7}, rot = {0, 0, 90}}):mirror("x", {name = "wheel2"})
```

### array

```
object:array(count, step, {join=false, weld=0.0001, linked=false}) -> list of objects
```

Repeats the object in a straight line. Copies get the next free numbers as names, and the list starts with the object itself.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `count` | whole number | required | number of objects, this one included |
| `step` | {x, y, z} | required | distance from each object to the next |
| `join` | true or false | `false` | make one mesh and return this object instead of a list, without copies of what is below it |
| `weld` | number | `0.0001` | largest distance between vertices that become one where the parts of a mesh meet |
| `linked` | true or false | `false` | make instances, as object:instance does |

```lua
local wall = box("wall", {2, 1, 0.1})
wall:subtract(box("slot1", {0.1, 0.6, 1, at = {-0.8, 0, 0}}):array(9, {0.2, 0, 0}))
box("stair", {1, 0.2, 0.3, at = {3, 0.1, 0}}):array(8, {0, 0.2, -0.3})
```

### array_around

```
object:array_around(count, {axis="y", around={0, 0, 0}, angle=360, rise=0, join=false, weld=0.0001, linked=false}) -> list of objects
```

Repeats the object in a circle around an axis, for bolts, spokes and teeth. Names and list are like those of array.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `count` | whole number | required | number of objects, this one included |
| `axis` | "x" or "y" or "z" | `"y"` | direction of the axis |
| `around` | {x, y, z} | `{0, 0, 0}` | point on the axis |
| `angle` | number | `360` | degrees from the first to the last object, a full circle has equal gaps everywhere |
| `rise` | number | `0` | distance along the axis from each object to the next, for spirals |
| `join` | true or false | `false` | make one mesh and return this object instead of a list, without copies of what is below it |
| `weld` | number | `0.0001` | largest distance between vertices that become one where the parts of a mesh meet |
| `linked` | true or false | `false` | make instances, as object:instance does |

```lua
local hub = cylinder("hub", {r = 0.2, h = 0.05})
hub:subtract(cylinder("hole1", {r = 0.02, h = 1, at = {0.15, 0, 0}}):array_around(6))
box("step1", {1, 0.05, 0.3, at = {1.5, 0, 0}}):array_around(12, {angle = 270, rise = 0.18})
```

### array_along

```
object:array_along(points, {[count], [distance], smooth=false, closed=false, turn="path", join=false, weld=0.0001, linked=false}) -> list of objects
```

Places the object and its copies at equal distances along a path, for fences, rivets and chains. The object itself moves to the first point. Names and list are like those of array.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `points` | list of {x, y, z} | required | path for the position of the objects |
| `count` | whole number |  | number of objects, this one included |
| `distance` | number |  | use as many objects as fit at about this distance instead |
| `smooth` | true or false | `false` | a smooth curve through the points instead of straight lines |
| `closed` | true or false | `false` | whether the path returns to its first point |
| `turn` | "path" or "upright" or "none" | `"path"` | whether +Z of the objects follows the path, only to the sides, or not at all |
| `join` | true or false | `false` | make one mesh and return this object instead of a list, without copies of what is below it |
| `weld` | number | `0.0001` | largest distance between vertices that become one where the parts of a mesh meet |
| `linked` | true or false | `false` | make instances, as object:instance does |

```lua
local path = {{0, 0, 0}, {2, 0, 1}, {4, 0, 0}, {5, 0, -3}}
box("post1", {0.1, 1, 0.1, anchor = "bottom"}):array_along(path, {distance = 0.8, smooth = true})
local frame = {{0, 1, 0}, {1, 1, 0}, {1, 2, 0}, {0, 2, 0}}
sphere("bulb1", {r = 0.03}):array_along(frame, {count = 16, closed = true})
```

### pivot

```
object:pivot(point) -> object
```

Moves the point around which the object turns and scales, without moving the object or anything below it, for example to a hinge.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `point` | {x, y, z} | required | new position of the object in scene coordinates |

```lua
local lid = box("lid", {0.4, 0.02, 0.3, at = {0, 0.3, 0}})
lid:pivot({0, 0.29, -0.15}):rotate({-60, 0, 0})
```

### join

```
object:join(others) -> selection
```

Puts the meshes of other objects into this one without cutting anything, so that many loose parts become one object. All faces keep their tags. It is fast, but use union for a body without hidden faces. Returns the faces of the others.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `others` | object or list of objects | required | one or several objects, which are deleted |

```lua
local stool = cylinder("stool", {r = 0.2, h = 0.04, at = {0, 0.45, 0}})
stool:join(cylinder("leg1", {r = 0.02, h = 0.45, at = {0.14, 0.22, 0}}):array_around(3))
```

### instance

```
object:instance(name) -> object
```

Copies the object with everything below it like duplicate, but every later edit of a mesh changes the original and all of its instances. Place, rotation and scale are independent.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `name` | text | required | unique name of the copy |

```lua
local window = box("window1", {1, 1.2, 0.1})
window:instance("window2"):move({2, 0, 0})
window:faces("front"):inset(0.08):extrude(-0.04)
```

### unlink

```
object:unlink() -> object
```

Makes an instance and everything below it independent, so that it can be edited without the others.

```lua
local posts = box("post1", {0.1, 1, 0.1}):array(5, {1, 0, 0}, {linked = true})
posts[5]:unlink():faces("top"):extrude(0.2)
```

### solidify

```
object:solidify(thickness, {side="inside"}) -> inside, rim
```

Gives an open surface a thickness, for cups, pipes, sheets and housings. Returns the new faces on the inside and around the openings, which have the tags inside and rim. Bevel afterwards.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `thickness` | number | required | distance between both surfaces in scene units |
| `side` | "inside" or "outside" or "center" | `"inside"` | where the material is added, inside keeps the outer size |

```lua
local cup = cylinder("cup", {r = 0.04, h = 0.1, seg = 32})
cup:faces("top"):delete()
local inside, rim = cup:solidify(0.004)
rim:outline():bevel(0.001, {seg = 2})
```

## uv

Lay the surface flat for a texture. Unwrap when the shape is done: later edits keep the texture, but new faces only continue the one of their neighbours and may cover other parts of the image. Check the result with the view mode checker, the squares should be even.

```lua
local crate = box("crate", {1, 0.6, 0.6, at = {0, 0.3, 0}})
crate:faces("front"):inset(0.08):extrude(-0.03):tag("panel")
crate:edges({sharp = 30}):bevel(0.01)
crate:unwrap()
-- A wall for bricks that repeat every metre
box("wall", {4, 2.5, 0.2, at = {0, 1.25, -2}}):project("box", {size = 1})
```

### unwrap

```
object:unwrap({[size], [angle], seams="auto", straighten=true, image=1024, padding=4}) -> object
```

Lays the surface flat with little distortion: cut at hard edges and behind round bodies, and everything with the same scale. Cylinders and cones are unrolled exactly. Of a group, each object gets its own image.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `size` | number |  | length of one repetition of the texture in metres, for a texture that repeats. Without it all islands are packed into one image without overlaps |
| `angle` | number |  | cut at edges that bend more than this in degrees, instead of those that look hard |
| `seams` | "auto" or "only" | `"auto"` | only cuts nothing but the edges that seam has marked |
| `straighten` | true or false | `true` | turns strips of quads, as on pipes, into rectangles |
| `image` | whole number | `1024` | width and height of the image in pixels |
| `padding` | number | `4` | space between islands in pixels, so that colours do not run into each other |

```lua
cylinder("barrel", {r = 0.3, h = 0.9, seg = 32}):unwrap()
-- Boards with a wood texture that repeats every 2 metres
box("board", {2, 0.02, 0.1, at = {0, 1, 0}}):unwrap({size = 2})
```

### unwrap

```
selection:unwrap({[size], [angle], seams="auto", straighten=true, image=1024, padding=4}) -> selection
```

Lays only these faces flat again. Without a size all islands are packed anew, and the others keep their shape.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `size` | number |  | length of one repetition of the texture in metres, for a texture that repeats. Without it all islands are packed into one image without overlaps |
| `angle` | number |  | cut at edges that bend more than this in degrees, instead of those that look hard |
| `seams` | "auto" or "only" | `"auto"` | only cuts nothing but the edges that seam has marked |
| `straighten` | true or false | `true` | turns strips of quads, as on pipes, into rectangles |
| `image` | whole number | `1024` | width and height of the image in pixels |
| `padding` | number | `4` | space between islands in pixels, so that colours do not run into each other |

```lua
local box1 = box("box1", 1):unwrap()
box1:faces("top"):extrude(0.5)
box1:faces("wall"):unwrap()
```

### project

```
object:project(shape, {[size], [axis]}) -> object
```

Projects a texture onto the surface without cutting it apart, so sides may share parts of the image. Best for textures that repeat: with a size, they continue from one object to the next. Around a cylinder or sphere they fit a whole number of times.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `shape` | "box" or "plane" or "cylinder" or "sphere" | required | where the texture comes from. With box each face gets it from the side it looks to |
| `size` | number |  | length of one repetition of the texture in metres. Without it the texture fits once |
| `axis` | {x, y, z} |  | axis of a cylinder or sphere, or the direction that a plane looks to. Upwards or the direction of the faces if missing |

```lua
box("floor", {6, 0.1, 4}):project("box", {size = 1})
sphere("globe", {r = 0.2, at = {0, 1, 0}}):project("sphere")
```

### project

```
selection:project(shape, {[size], [axis]}) -> selection
```

Projects a texture onto the faces, for example a label or a screen.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `shape` | "box" or "plane" or "cylinder" or "sphere" | required | where the texture comes from. With box each face gets it from the side it looks to |
| `size` | number |  | length of one repetition of the texture in metres. Without it the texture fits once |
| `axis` | {x, y, z} |  | axis of a cylinder or sphere, or the direction that a plane looks to. Upwards or the direction of the faces if missing |

```lua
local can = cylinder("can", {r = 0.033, h = 0.12, seg = 32})
can:unwrap():faces("side"):project("cylinder")
local tv = box("tv", {1.2, 0.7, 0.05, at = {0, 1, 0}}):unwrap()
tv:faces("front"):inset(0.02):tag("screen"):project("plane")
```

### adjust_uv

```
selection:adjust_uv({[move], [scale], turn=0}) -> selection
```

Moves, scales and turns the place of faces in the image. Use it to shift a texture that repeats, or to give important faces more pixels before pack with even = false.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `move` | {x, y} |  | way to the right and up, where 1 is the whole image |
| `scale` | {x, y} or number |  | size in the image compared with before. With 2, a texture that repeats is half as large on the model |
| `turn` | number | `0` | degrees to the left around their middle |

```lua
local wall = box("wall", {3, 2.5, 0.2}):project("box", {size = 1})
-- The bricks start with half a stone
wall:faces("front"):adjust_uv({move = {0.125, 0}})
local radio = box("radio", {0.3, 0.2, 0.1, at = {0, 2, 0}}):unwrap()
radio:faces("front"):adjust_uv({scale = 2})
pack(radio, {even = false})
```

### pack

```
pack(objects, {[image], [density], padding=4, rotate=true, by="all", stack="none", even=true}) -> {images, islands, stacked, image, used, density}
```

Lets objects share one image, so that an engine draws them at once. Everywhere is the same number of pixels for each metre. What has no texture coordinates is unwrapped first. Returns the size of the image, its used part, of which 0.8 is good, and the pixels for each metre. If there are several images, these are the largest size and the lowest other values.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `objects` | object or list of objects | required | objects with everything below them |
| `image` | whole number |  | width and height of the image in pixels, 1024 if missing, or as small as the density allows |
| `density` | number |  | pixels for each metre, as many as fit if missing. Games often use 512 for props and 1024 for what is seen closely |
| `padding` | number | `4` | space between islands in pixels, so that colours do not run into each other |
| `rotate` | true or false | `true` | turns islands by 90 degrees if it saves space. Not for textures with a direction, such as wood |
| `by` | "all" or "object" or "material" | `"all"` | what gets an image of its own: everything together, each of the given objects with all below it, or each tag that starts with mat. |
| `stack` | "none" or "equal" or "mirrored" | `"none"` | islands with the same form share their pixels, which leaves more for all. With mirrored also left and right sides, but then text on them is mirrored too |
| `even` | true or false | `true` | whether everywhere is the same density. Without it, islands of an object keep their relative size, as set by adjust_uv |

```lua
local barrel = cylinder("barrel", {r = 0.3, h = 0.9, seg = 32})
local crate = box("crate", {0.6, 0.6, 0.6, at = {1, 0, 0}})
print(pack({barrel, crate}, {image = 2048}))
-- All sides of the crate show the same boards
print(pack({barrel, crate}, {density = 512, stack = "equal"}))
```

### seam

```
selection:seam([kind]) -> selection
```

Decides for edges, or for the outline of faces, whether unwrap cuts the texture there.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `kind` | "cut" or "join" or "auto" | `"cut"` | join keeps both sides together, and auto lets unwrap decide again |

```lua
local pole = cylinder("pole", {r = 0.1, h = 2, seg = 16})
-- Cut on the right side instead of the back
pole:faces("side"):edges({near = {0.1, 0, 0}}):seam()
pole:unwrap()
```

## cleanup

Merge, split and convert elements, and apply scale.

### merge

```
selection:merge([distance]) -> selection
```

Joins vertices that are in the same place, for example after an import. Returns the joined vertices.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `distance` | number | `0.0001` | largest distance between vertices that become one |

```lua
local crate = box("crate", 1)
print(#crate:verts():merge())
```

### split

```
selection:split() -> selection
```

Cuts the mesh open along edges, or separates faces from the others, without moving anything. Returns the same selection.

```lua
local chest = box("chest", 1)
chest:faces("top"):split():move({0, 0.2, 0})
```

### triangulate

```
selection:triangulate() -> selection
```

Splits the faces into triangles and returns them.

```lua
cylinder("can", {r = 0.1, h = 0.2}):faces("top"):triangulate()
```

### to_quads

```
selection:to_quads([angle]) -> selection
```

Joins pairs of triangles with the same tags to quads, for example after an import. Returns the resulting faces.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `angle` | number | `40` | largest angle between two triangles in degrees |

```lua
local crate = box("crate", 1)
crate:faces():triangulate():to_quads()
```

### apply

```
object:apply() -> object
```

Moves rotation and scale into the mesh, so that the object has none. Nothing changes its place.

```lua
box("crate", 1):scale({2, 1, 1}):apply()
```

## check

Find and repair faults, check sizes and contact, and compare with an image. Inspecting a scene and exporting it report faults and floating parts on their own. If an outline differs from an image, correct width/height first and then the largest area.

### lint

```
lint([objects], {strict=false}) -> list of {fault, text, part}
```

Searches for faults of meshes. The list is empty if there are none. The fault is loose, seam, hole, inverted, degenerate, double, crossing, bent, faceted, shading, sliver, pole or ngon, and the part is a selection.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `objects` | object or list of objects |  | objects to check with everything below them, all if missing |
| `strict` | true or false | `false` | also what is only a problem sometimes: faceted, sliver, pole and ngon |

```lua
local tray = box("tray", {0.4, 0.05, 0.3})
tray:faces("top"):delete()
for _, found in lint(tray) do
  print(found.text)
  if found.fault == "hole" then found.part:fill() end
end
```

### repair

```
object:repair({[distance]}) -> {seams, turned, copies, ...}
```

Connects borders that lie on each other, turns faces outwards, divides bent faces, calculates wrong normals again, and removes loose vertices, faces without area and copies in the same place. Also works for everything below the object. Returns how many seams, turned, copies, degenerate, bent, shaded and loose elements there were.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `distance` | number |  | also closes gaps between borders up to this width |

```lua
local crate = box("crate", 1)
crate:faces("top"):split()
crate:flip()
print(crate:repair())
```

### floating

```
floating([objects]) -> list of {objects, distance, nearest}
```

Finds parts that hang in the air, because they touch neither the lowest part nor the height 0. Objects that hold each other are one part. Gaps below 0.15 % of the size count as contact.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `objects` | object or list of objects |  | objects to check with everything below them, all if missing |

```lua
box("table", {1, 0.7, 1, anchor = "bottom"})
box("book", {0.2, 0.03, 0.3, at = {0, 0.75, 0}})
for _, part in floating() do
  print(part.objects[1], part.distance, part.nearest)
end
```

### overlaps

```
overlaps([objects], {depth=0}) -> list of {a, b, depth, center}
```

Finds pairs of objects that reach into each other, the deepest first. The depth is the smallest side of the box around the common space, and missing if one of them is open.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `objects` | object or list of objects |  | objects to check with everything below them, all if missing |
| `depth` | number | `0` | only overlaps that are deeper |

```lua
local fender = box("fender", {0.3, 0.3, 0.6})
local wheel = cylinder("wheel", {r = 0.3, h = 0.2, at = {0.2, 0, 0}, rot = {0, 0, 90}})
for _, found in overlaps({fender, wheel}, {depth = 0.01}) do
  print(found.a:name(), found.b:name(), found.depth)
end
```

### expect

```
expect([objects], {[tris], [size], tolerance=0.01, connected=false, [overlap], clean=false}) -> true or false
```

Checks what the model shall be like, and returns whether it is. Everything that differs is a warning. To undo the whole script in that case, write assert(expect(...)).

| Name | Value | Default | Meaning |
|---|---|---|---|
| `objects` | object or list of objects |  | objects to check with everything below them, all if missing |
| `tris` | whole number |  | largest number of triangles |
| `size` | {x, y, z} or number |  | size of the box around everything |
| `tolerance` | number | `0.01` | how much the size may differ, as a part of its largest side |
| `connected` | true or false | `false` | whether nothing may float |
| `overlap` | number |  | how deep objects may reach into each other |
| `clean` | true or false | `false` | whether meshes must have no faults |

```lua
box("seat", {0.4, 0.04, 0.4, at = {0, 0.43, 0}})
cylinder("leg", {r = 0.03, h = 0.415, seg = 16, anchor = "bottom"})
expect({size = {0.4, 0.45, 0.4}, tris = 500, connected = true, clean = true})
```

### compare

```
compare(path, [objects], {view="front"}) -> score, text
```

Compares the outline of the model with an image of the real object, which needs a plain or transparent background. Position and size do not matter, only the form. The score is the common part of both areas, from 0 to 1, and the text says where they differ. A script can try several values and keep the best one.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `path` | text | required | PNG, JPEG or WebP file |
| `objects` | object or list of objects |  | objects to check with everything below them, all if missing |
| `view` | text | `"front"` | direction of the image, a name or angles as in the view tool |

```lua
local best = {score = 0}
for width = 0.2, 1, 0.1 do
  local body = box("body", {width, 1, 0.2})
  local score, text = compare("photo.png", body, {view = "front"})
  if score > best.score then best = {score = score, width = width, text = text} end
  body:delete()
end
print(best)
```

## game

Fewer triangles, levels of detail and collision hulls. Finish the model first: export_game makes everything again from the current state, and the scene keeps only the model itself. Put the parts of one prop below one object. Before you reduce the model itself, try it with a duplicate and look at both.

### reduce

```
object:reduce({[tris], [error]}) -> object
```

Removes the details that matter least, from the object and everything below it, until the number of triangles or the error is reached. Borders of your own tags, such as mat.wood, and of texture coordinates stay, and closed meshes stay closed. Do it at the end, since loops and the edges of bevels are gone afterwards.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `tris` | whole number |  | how many triangles may remain |
| `error` | number |  | how far the surface may move, as a length |

```lua
local ball = sphere("ball", {r = 0.5, seg = 48})
ball:duplicate("far"):move({1.5, 0, 0}):reduce({tris = 200})
ball:reduce({error = 0.002})
print(ball:stats().triangles)
```

### hulls

```
object:hulls([max], {error=0.05, verts=32}) -> list of objects
```

Creates convex hulls around the object and everything below it, as engines need them for collisions. They are new objects in the same place, named like table_hull1. export_game makes its own, so delete these after a look at them.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `max` | whole number | `8` | largest number of hulls |
| `error` | number | `0.05` | how much larger than the shape the hulls may be, 0.05 is 5 % of its volume |
| `verts` | whole number | `32` | largest number of vertices of a hull |

```lua
local table = box("table", {1, 0.05, 1, at = {0, 0.7, 0}})
for x = -1, 1, 2 do
  table:union(box("leg" .. x, {0.05, 0.7, 0.9, at = {x * 0.4, 0.35, 0}}))
end
print(#table:hulls(4))
```

### export_game

```
export_game(path, [objects], {[lods], hulls=8, error=0.05, verts=32, engine="unity"}) -> text
```

Writes objects like export does, with levels of detail and collision hulls. An object table becomes a group with table_LOD0, table_LOD1 and so on, and its hulls. Levels that would save less than a tenth are left out. Returns what each object got.

| Name | Value | Default | Meaning |
|---|---|---|---|
| `path` | text | required | file name with extension |
| `objects` | object or list of objects |  | each of them gets its own levels and hulls, together with everything below it, all objects without a parent if missing |
| `lods` | number or list of numbers |  | triangles of each further level, up to 1 as a part of all, above as a number, {0.5, 0.25, 0.1} if missing, {} for none |
| `hulls` | whole number | `8` | largest number of collision hulls of each object, 0 for none |
| `error` | number | `0.05` | how much larger than the shape the hulls may be, 0.05 is 5 % of its volume |
| `verts` | whole number | `32` | largest number of vertices of a hull |
| `engine` | "unity" or "godot" or "unreal" | `"unity"` | sets the axes and the unit as for export, and how the hulls are named: table_col1, table_col1-convcolonly or UCX_table_LOD0_01 |

```lua
local vase = lathe("vase", {{0, 0}, {0.1, 0}, {0.15, 0.2}, {0.05, 0.3}, {0, 0.3}})
print(export_game("vase.glb"))
export_game("vase_godot.glb", vase, {lods = {}, hulls = 1, engine = "godot"})
```
