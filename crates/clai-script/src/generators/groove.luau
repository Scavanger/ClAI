-- The edges become narrow strips in the surface. A copy of them gets a thickness and is cut out, so
-- that the groove is open where it ends at an edge or meets another groove
local o, edges, object = ...
if o.width <= 0 or o.depth <= 0 then error("'width' and 'depth' must be larger than zero", 0) end
if not object:stats().closed then
  error("only closed objects can have grooves, use solidify or fill first", 0)
end
edges:bevel(o.width / 2, {profile = 0.25}):tag("groove.new")
local cutter = object:duplicate(object:name() .. "~cutter")
for _, child in cutter:children() do child:delete() end
cutter:faces("!groove.new"):delete()
for tag in cutter:tags().faces do cutter:faces(tag):untag(tag) end
cutter:solidify(2 * o.depth, {side = "center"})
return object:subtract(cutter):untag("cut"):untag("inside"):untag("rim"):tag("groove")
