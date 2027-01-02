//! Functions that change the shape of a whole object.

use crate::call::{Call, Fail, Ret};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::glam::{DAffine3, DVec2, DVec3};
use clai_mesh::{Deform, Mesh};
use clai_scene::NodeId;

pub const TOPIC: Topic = Topic {
    name: "deform",
    doc: "Deform whole objects, or lay flat ones onto a surface. Bends need edges across: create \
          the shape with seg or hseg, or add some with loop_cut. Build details for round bodies \
          flat, wrap them, and then join or cut them with union or subtract.",
    is_special: true,
    example: "",
    funcs: FUNCS,
};

const ALONG: &[Param] = &[
    Param::with(
        "axis",
        Kind::Choice(&["x", "y", "z"]),
        Default::Text("y"),
        "own axis from the lower to the upper end",
    ),
    Param::optional(
        "range",
        Kind::Range,
        "part of the length that changes its shape, {0, 1} if missing",
    ),
];

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "bend",
        params: &[Param::required(
            "degrees",
            Kind::Num,
            "angle between both ends",
        )],
        options: Options {
            list: None,
            groups: &[
                &[
                    Param::optional(
                        "toward",
                        Kind::Vec3,
                        "own direction to which the upper end goes, +X if missing, +Y for the axis x",
                    ),
                    Param::with(
                        "center",
                        Kind::Bool,
                        Default::Bool(false),
                        "keep the middle in place instead of the lower end, so that both ends move",
                    ),
                ],
                ALONG,
            ],
        },
        returns: "object",
        doc: "Bends the object along one of its own axes. It needs enough edges across to become \
              round.",
        example: r#"local pipe = cylinder("pipe", {r = 0.05, h = 1, seg = 16, hseg = 12})
pipe:bend(90)
box("arch", {0.2, 3, 0.4, seg = {1, 24, 1}}):bend(180, {toward = {0, 0, 1}})"#,
        run: |call| {
            let angle = call.args.get("degrees")?;
            let toward = call.args.opt("toward")?;
            let is_centered = call.args.get("center")?;
            deform(call, "bend", |axis| Deform::Bend {
                angle,
                toward: toward.unwrap_or(if axis == DVec3::X { DVec3::Y } else { DVec3::X }),
                is_centered,
            })
        },
    },
    Func {
        on: On::Object,
        name: "twist",
        params: &[Param::required(
            "degrees",
            Kind::Num,
            "angle between both ends",
        )],
        options: Options {
            list: None,
            groups: &[ALONG],
        },
        returns: "object",
        doc: "Turns the upper end of the object around one of its own axes. It needs enough \
              edges across to become round.",
        example: r#"box("bar", {0.05, 1, 0.05, seg = {1, 30, 1}}):twist(360, {range = {0.2, 0.8}})"#,
        run: |call| {
            let angle = call.args.get("degrees")?;
            deform(call, "twist", |_| Deform::Twist(angle))
        },
    },
    Func {
        on: On::Object,
        name: "taper",
        params: &[Param::required(
            "factor",
            Kind::Num,
            "size of the upper end compared with now",
        )],
        options: Options {
            list: None,
            groups: &[ALONG],
        },
        returns: "object",
        doc: "Makes the object thinner or thicker towards the upper end of one of its own axes.",
        example: r#"box("leg", {0.06, 0.7, 0.06}):rotate({180, 0, 0}):taper(0.6)"#,
        run: |call| {
            let factor = call.args.get("factor")?;
            deform(call, "", |_| Deform::Taper(factor))
        },
    },
    Func {
        on: On::Object,
        name: "wrap",
        params: &[Param::required(
            "onto",
            Kind::Object,
            "object with the surface",
        )],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "offset",
                Kind::Num,
                Default::Num(0.0),
                "distance from the surface, negative to sink in",
            )]],
        },
        returns: "object",
        doc: "Lays a flat object onto the surface of another one, for vents, ribs and signs on \
              round bodies. Place it in front of the surface, with its own +Z pointing away from \
              it. Lengths along the surface stay the same, and the plane through its position \
              comes to lie on the surface. Edges are added where the surface bends.",
        example: r#"local tank = cylinder("tank", {r = 0.5, h = 1, seg = 64})
local vent = box("vent", {0.6, 0.3, 0.06, at = {0, 0, 1}})
vent:faces("front"):vent(5, {border = 0.03, depth = 0.02})
tank:union(vent:wrap(tank))"#,
        run: |call| {
            let (object, onto): (_, NodeId) = (call.object()?, call.args.get("onto")?);
            let offset = call.args.get("offset")?;
            if object == onto {
                return Err(Fail::new("an object cannot lie on itself"));
            }
            let scene = &mut call.state.scene;
            let mut target = Mesh::clone(scene.mesh(onto)?);
            target.transform(&scene.world(onto)?);
            let world = scene.world(object)?;
            let z = world.matrix3.z_axis.normalize_or_zero();
            let x = world.matrix3.x_axis.reject_from(z).normalize_or_zero();
            let frame = DAffine3::from_cols(x, z.cross(x), z, world.translation);
            let beyond = scene
                .mesh_mut(object)?
                .edit_in(&world, |mesh| mesh.wrap(&target, &frame, offset))?;
            if beyond > 0 {
                let [object, onto] = [object, onto].map(|id| scene.node(id).map(|n| n.name()));
                let warning = format!(
                    "wrap: a part of {} lies beyond the border of {}",
                    object?, onto?
                );
                call.state.warnings.push(warning);
            }
            Ok(Ret::Object(object))
        },
    },
];

/// Deforms an object along one of its own axes. The name is for a warning if the object has
/// too few vertices for a round shape.
fn deform(call: &mut Call, name: &str, shape: impl FnOnce(DVec3) -> Deform) -> Result<Ret, Fail> {
    let object = call.object()?;
    let axis = match call.args.get::<String>("axis")?.as_str() {
        "x" => DVec3::X,
        "z" => DVec3::Z,
        _ => DVec3::Y,
    };
    let range = call.args.opt::<DVec2>("range")?;
    let range = range.map_or([0.0, 1.0], |range| range.to_array());
    // The own axes, but the size in the scene
    let world = call.state.scene.world(object)?;
    let size = world.to_scale_rotation_translation().0;
    let mut mesh = call.state.scene.mesh_mut(object)?;
    let is_round = name.is_empty() || mesh.has_sections(axis);
    mesh.edit_in(&DAffine3::from_scale(size), |mesh| {
        mesh.deform(axis, range, shape(axis))
    })?;
    drop(mesh);
    if !is_round {
        let object = call.state.scene.node(object)?.name();
        let warning = format!(
            "{name}: {object} has no edges between both ends and stays angular, add some with \
             seg, hseg or loop_cut first"
        );
        call.state.warnings.push(warning);
    }
    Ok(Ret::Object(object))
}
