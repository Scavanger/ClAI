//! Cuts a model open, so that an image shows holes, inner walls and thicknesses.

use crate::{RenderError, View};
use clai_mesh::glam::{DAffine3, DVec3};
use clai_mesh::{Bounds, FaceId, Keep, Look, Mesh, PlaneCut};
use std::fmt;
use std::str::FromStr;

const AXES: [&str; 3] = ["x", "y", "z"];

/// A plane across the model. The half towards the camera is not drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// 0 to 2 for X, Y and Z.
    axis: usize,
    /// Position on the axis, the middle of the shown part if `None`.
    at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown section '{0}', use x, y or z for the middle, or a position such as 'x=0.2'")]
pub struct UnknownSection(String);

impl FromStr for Section {
    type Err = UnknownSection;

    fn from_str(text: &str) -> Result<Self, UnknownSection> {
        let unknown = || UnknownSection(text.to_owned());
        let (name, at) = match text.split_once('=') {
            Some((name, at)) => (name, Some(at.trim().parse::<f64>().map_err(|_| unknown())?)),
            None => (text, None),
        };
        let name = name.trim();
        let axis = AXES.iter().position(|axis| axis.eq_ignore_ascii_case(name));
        match axis {
            Some(axis) if at.is_none_or(f64::is_finite) => Ok(Self { axis, at }),
            _ => Err(unknown()),
        }
    }
}

/// A section with a position and a direction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane {
    axis: usize,
    at: f64,
    /// The position for people.
    label: f64,
    /// Looks to the half that is not drawn.
    normal: DVec3,
}

/// What a section leaves of a mesh.
pub(crate) enum Remains {
    Everything,
    Nothing,
    /// The mesh behind the plane and the faces that close it there.
    Part(Box<Mesh>, Vec<FaceId>),
}

impl fmt::Display for Plane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}={}", AXES[self.axis], self.label)
    }
}

/// Without digits that say nothing for a model of this size.
fn rounded(value: f64, size: f64) -> f64 {
    let digits = 10f64.powi(4 - size.log10().floor() as i32);
    let rounded = (value * digits).round() / digits;
    // Without a minus sign at zero
    if rounded == 0.0 { 0.0 } else { rounded }
}

impl Plane {
    /// Places a section in a model. `shown` is the part that fills the image.
    pub fn new(
        section: Section,
        views: &[View],
        model: Bounds,
        shown: Bounds,
    ) -> Result<Self, RenderError> {
        let axis = section.axis;
        let at = section.at.unwrap_or(shown.center()[axis]);
        let (min, max) = (model.min[axis], model.max[axis]);
        if at <= min || at >= max {
            let [min, max] = [min, max].map(|end| rounded(end, max - min));
            return Err(RenderError::Section(format!(
                "the section at {name}={at} misses the model, which reaches from {name}={min} to \
                 {name}={max}",
                name = AXES[axis],
            )));
        }
        // From the side, both halves would show the same
        let directions = views.iter().map(|view| view.axes().z_axis[axis]);
        let direction = directions.into_iter().find(|d| d.abs() > 1e-6);
        let mut normal = DVec3::ZERO;
        normal[axis] = direction.unwrap_or(1.0).signum();
        Ok(Self {
            axis,
            at,
            label: rounded(at, max - min),
            normal,
        })
    }

    /// A section at the same position for another model.
    pub fn section(&self) -> Section {
        Section {
            axis: self.axis,
            at: Some(self.at),
        }
    }

    pub fn cut(&self, mesh: &Mesh, world: &DAffine3) -> Result<Remains, RenderError> {
        let heights = mesh.verts().map(|v| {
            let height = world.transform_point3(mesh.point(v))[self.axis] - self.at;
            height * self.normal[self.axis]
        });
        let (min, max) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), h| {
            (min.min(h), max.max(h))
        });
        let slack = 1e-9 * (max - min);
        if max <= slack {
            return Ok(Remains::Everything);
        }
        if min >= -slack {
            return Ok(Remains::Nothing);
        }

        let mut point = DVec3::ZERO;
        point[self.axis] = self.at;
        let point = world.inverse().transform_point3(point);
        let normal = world.matrix3.transpose() * self.normal;
        let cut = |close: bool| -> Result<(Mesh, PlaneCut), clai_mesh::EditError> {
            let mut part = mesh.clone();
            let all = part.select_all(clai_mesh::Element::Face);
            let cut = part.plane_cut(&all, point, normal, Keep::Back, close)?;
            part.set_look(&cut.edges, Look::Hard)?;
            Ok((part, cut))
        };
        // A surface that cannot be closed is still worth an image
        let (part, cut) = cut(true).or_else(|_| cut(false)).map_err(|error| {
            RenderError::Section(format!("this section is not possible: {error}"))
        })?;
        let caps = part.faces_of(&cut.caps)?;
        Ok(Remains::Part(Box::new(part), caps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_have_an_axis_and_a_position() {
        let parse = |text: &str| text.parse::<Section>();
        assert_eq!(parse("x"), Ok(Section { axis: 0, at: None }));
        let at = Some(-0.25);
        assert_eq!(parse(" Z = -0.25 "), Ok(Section { axis: 2, at }));
        for text in ["", "w", "x=", "x=nan", "0.2", "x=1=2"] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
