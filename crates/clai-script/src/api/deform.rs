//! Functions that change the shape of a whole object.

use crate::call::{Call, Fail, Ret};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::Deform;
use clai_mesh::glam::{DAffine3, DVec2, DVec3};

pub const TOPIC: Topic = Topic {
    name: "deform",
    doc: "Bend, twist or taper whole objects.",
    is_special: true,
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
    let mesh = call.state.scene.mesh_mut(object)?;
    let is_round = name.is_empty() || mesh.has_sections(axis);
    mesh.edit_in(&DAffine3::from_scale(size), |mesh| {
        mesh.deform(axis, range, shape(axis))
    })?;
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
