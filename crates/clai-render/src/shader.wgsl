// Surfaces and lines of all display modes.

struct View {
    view: mat4x4<f32>,
    projection: mat4x4<f32>,
    // In pixels
    size: vec2<f32>,
    near: f32,
    // Width of a pixel in the scene. With perspective, at a distance of 1.
    pixel: f32,
    perspective: u32,
    mode: u32,
    // Pixels for each pixel of line widths, larger than 1 on screens with a high resolution
    scale: f32,
}

@group(0) @binding(0) var<uniform> view: View;

fn to_linear(color: vec3<f32>) -> vec3<f32> {
    return select(
        pow((color + 0.055) / 1.055, vec3(2.4)),
        color / 12.92,
        color <= vec3(0.04045),
    );
}

struct Surface {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
}

@vertex
fn surface_vertex(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
) -> Surface {
    var out: Surface;
    out.position = view.projection * view.view * vec4(position, 1.0);
    out.normal = normal;
    out.color = color;
    out.uv = uv;
    return out;
}

// 0 and 1 in turns, with the mean of all squares that a pixel covers
fn checker(place: vec2<f32>, width: vec2<f32>) -> f32 {
    let low = abs(fract((place - 0.5 * width) * 0.5) - 0.5);
    let high = abs(fract((place + 0.5 * width) * 0.5) - 0.5);
    let mean = 2.0 * (low - high) / width;
    return 0.5 - 0.5 * mean.x * mean.y;
}

const TAGS = 1u;
const NORMALS = 2u;

@fragment
fn surface_fragment(in: Surface, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let normal = normalize(in.normal) * select(-1.0, 1.0, is_front);
    var color = in.color.rgb;
    let squares = checker(in.uv, max(fwidth(in.uv), vec2(1e-5)));
    if in.color.a < 0.5 {
        color = mix(color * 0.8, vec3(0.96), squares);
    }
    if !is_front {
        // Stripes, because in some modes a plain colour could have another meaning
        let stripe = fract((in.position.x + in.position.y) / (8.0 * view.scale)) < 0.5;
        color = select(vec3(0.95, 0.45, 0.45), vec3(0.80, 0.12, 0.16), stripe);
    } else if view.mode == NORMALS {
        return vec4(to_linear(normal * 0.5 + 0.5), 1.0);
    }
    color = to_linear(color);

    // The light moves with the camera, so every view is lit well
    let seen = (view.view * vec4(normal, 0.0)).xyz;
    let key = max(dot(seen, normalize(vec3(-0.45, 0.75, 0.6))), 0.0);
    let fill = max(dot(seen, normalize(vec3(0.7, 0.0, 0.7))), 0.0);
    let sky = 0.5 + 0.5 * normal.y;
    var light = 0.2 + 0.14 * sky + 0.74 * key + 0.1 * fill;
    if view.mode == TAGS {
        // Colours have to look like those in the legend
        light = 0.65 + 0.35 * light;
    }
    return vec4(color * light, 1.0);
}

struct Line {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
}

// Two triangles for each line, because lines of the graphics adapter are always thin
@vertex
fn line_vertex(
    @builtin(vertex_index) corner: u32,
    @location(0) start: vec3<f32>,
    @location(1) end: vec3<f32>,
    @location(2) color: vec4<f32>,
    // Width, and distance by which the line is moved towards the camera, in pixels
    @location(3) shape: vec2<f32>,
) -> Line {
    var out: Line;
    out.color = vec4(to_linear(color.rgb), color.a);

    let width = shape.x * view.scale;
    let lift = shape.y * view.scale;
    var a = lifted((view.view * vec4(start, 1.0)).xyz, lift);
    var b = lifted((view.view * vec4(end, 1.0)).xyz, lift);
    if view.perspective == 1u {
        // What lies behind the camera cannot be projected
        let limit = -view.near;
        if a.z > limit && b.z > limit {
            out.position = vec4(0.0, 0.0, -1.0, 1.0);
            return out;
        }
        if a.z > limit {
            a = mix(b, a, (limit - b.z) / (a.z - b.z));
        } else if b.z > limit {
            b = mix(a, b, (limit - a.z) / (b.z - a.z));
        }
    }
    let from_a = view.projection * vec4(a, 1.0);
    let to_b = view.projection * vec4(b, 1.0);
    let step = (to_b.xy / to_b.w - from_a.xy / from_a.w) * view.size;
    let distance = length(step);
    var along = vec2(1.0, 0.0);
    if distance > 1e-6 {
        along = step / distance;
    }
    let across = vec2(-along.y, along.x);
    let is_end = corner >= 2u;
    let side = select(-1.0, 1.0, (corner & 1u) == 1u);
    out.position = select(from_a, to_b, is_end);
    let offset = (across * side + along * select(-1.0, 1.0, is_end)) * width;
    out.position += vec4(offset / view.size * out.position.w, 0.0, 0.0);
    return out;
}

// Keeps lines from sinking into the surface they belong to
fn lifted(point: vec3<f32>, pixels: f32) -> vec3<f32> {
    if view.perspective == 1u {
        return point * (1.0 - pixels * view.pixel);
    }
    return point + vec3(0.0, 0.0, pixels * view.pixel);
}

@fragment
fn line_fragment(in: Line) -> @location(0) vec4<f32> {
    return in.color;
}
