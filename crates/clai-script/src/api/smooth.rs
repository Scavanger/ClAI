//! Functions for round bodies from coarse meshes, and for the look of edges.

use super::edit::{edit, select, warn_reduced};
use crate::call::{Ret, Selected};
use crate::registry::{Default, Func, Kind, On, Options, Param, Topic};
use clai_mesh::Look;

pub const TOPIC: Topic = Topic {
    name: "smooth",
    doc: "Round bodies made from coarse meshes, and which edges look hard. For a round body, build \
          a simple shape from quads, add creases or supports to the edges that shall stay tight, \
          and subdivide at the end.",
    is_special: true,
    example: r#"local soap = box("soap", {0.09, 0.03, 0.06})
-- Edges with a support or a crease stay tight, all others become round
soap:faces("bottom"):outline():crease(0.6)
soap:faces("top"):inset(0.012):extrude(-0.004):outline():support(0.002)
soap:subdivide(3)"#,
    funcs: FUNCS,
};

const FUNCS: &[Func] = &[
    Func {
        on: On::Object,
        name: "subdivide",
        params: &[Param::with(
            "levels",
            Kind::Int,
            Default::Int(1),
            "how often, each time there are four times as many faces. 2 is usually enough",
        )],
        options: Options {
            list: None,
            groups: &[&[Param::with(
                "smooth",
                Kind::Bool,
                Default::Bool(true),
                "false keeps the shape and only adds faces",
            )]],
        },
        returns: "object",
        doc: "Divides all faces into quads and rounds the surface (Catmull-Clark). It shrinks at \
              corners. Open borders become smooth lines.",
        example: r#"local cushion = box("cushion", {0.5, 0.15, 0.5, seg = {3, 1, 3}})
cushion:subdivide(2)"#,
        run: |call| {
            let object = call.object()?;
            let (levels, is_smooth) = (call.args.get("levels")?, call.args.get("smooth")?);
            let world = call.state.scene.world(object)?;
            let mut mesh = call.state.scene.mesh_mut(object)?;
            mesh.edit_in(&world, |mesh| mesh.subdivide(levels, is_smooth))?;
            Ok(Ret::Object(object))
        },
    },
    Func {
        on: On::Selection,
        name: "crease",
        params: &[Param::with(
            "value",
            Kind::Num,
            Default::Num(1.0),
            "from 0 for round to 1 for sharp, 0.5 is a narrow rounding",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Sets how much edges resist a later subdivide. It adds no faces.",
        example: r#"local knob = cylinder("knob", {r = 0.02, h = 0.02, seg = 8})
knob:faces("bottom"):edges():crease()
knob:faces("top"):edges():crease(0.5)
knob:subdivide(3)"#,
        run: |call| {
            let value = call.args.get("value")?;
            select(call, |mesh, edges| {
                mesh.set_crease(edges, value)?;
                Ok(edges.clone())
            })
        },
    },
    Func {
        on: On::Selection,
        name: "support",
        params: &[Param::required(
            "width",
            Kind::Num,
            "distance of the new edges from the old ones, about the radius of the rounding",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Adds edges on both sides of the selected ones, so that they get a narrow rounding \
              with a later subdivide. The shape and the tags stay the same. Support all edges \
              that meet at a corner in one call. Returns the new faces.",
        example: r#"local case = box("case", {0.3, 0.1, 0.2})
case:faces("top"):inset(0.02):extrude(-0.02)
case:edges({sharp = 30}):support(0.005)
case:subdivide(2)"#,
        run: |call| {
            let wanted: f64 = call.args.get("width")?;
            let (object, (faces, width)) = edit(call, |mesh, edges| mesh.support(edges, wanted))?;
            warn_reduced(call, "support", object, [width, wanted])?;
            Ok(Ret::Selection(Selected {
                object,
                selection: faces,
            }))
        },
    },
    Func {
        on: On::Object,
        name: "shade",
        params: &[Param::required(
            "angle",
            Kind::Num,
            "largest angle between two faces in degrees at which the edge between them looks \
             smooth. It is 30 for new objects, 0 shows every face flat, 180 nothing hard",
        )],
        options: Options::NONE,
        returns: "object",
        doc: "Sets which edges look smooth, without changing the shape. Use it for round parts \
              with few segments and for a faceted look.",
        example: r#"cylinder("rod", {r = 0.01, h = 0.5, seg = 8}):shade(50)
sphere("gem", {r = 0.1, seg = 8, rings = 5, at = {0.3, 0, 0}}):shade(0)"#,
        run: |call| {
            let object = call.object()?;
            let angle = call.args.get("angle")?;
            call.state.scene.mesh_mut(object)?.set_smooth_angle(angle)?;
            Ok(Ret::Object(object))
        },
    },
    Func {
        on: On::Selection,
        name: "shade",
        params: &[Param::required(
            "look",
            Kind::Choice(&["hard", "smooth", "auto"]),
            "auto lets the angle decide again",
        )],
        options: Options::NONE,
        returns: "selection",
        doc: "Lets edges, or all edges of faces, look hard or smooth whatever their angle is.",
        example: r#"local dome = sphere("dome", {r = 0.2, seg = 16, rings = 8})
dome:edges({y = {-0.01, 0.01}}):shade("hard")"#,
        run: |call| {
            let look = match call.args.get::<String>("look")?.as_str() {
                "hard" => Look::Hard,
                "smooth" => Look::Smooth,
                _ => Look::Auto,
            };
            select(call, |mesh, selection| {
                mesh.set_look(selection, look)?;
                Ok(selection.clone())
            })
        },
    },
];
