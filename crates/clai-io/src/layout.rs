//! The coordinates that other programs expect.

use crate::space::Space;
use crate::{Format, IoError};
use clai_mesh::glam::DVec3;

/// A program that reads or has written a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Blender,
    Maya,
    Unity,
    Godot,
    Unreal,
}

impl App {
    pub const NAMES: &[&str] = &["blender", "maya", "unity", "godot", "unreal"];

    pub fn of(name: &str) -> Option<Self> {
        let all = [
            Self::Blender,
            Self::Maya,
            Self::Unity,
            Self::Godot,
            Self::Unreal,
        ];
        let index = Self::NAMES.iter().position(|other| *other == name)?;
        all.get(index).copied()
    }

    /// Coordinates in which the program does not have to turn or scale anything.
    fn space(self, format: Format) -> Space {
        match self {
            // Its importer for OBJ expects Y up
            Self::Blender if format == Format::Obj => Space::CLAI,
            Self::Blender => Space::z_up(1.0),
            Self::Maya => Space::y_up(0.01),
            Self::Unity | Self::Godot => Space::CLAI,
            // Things look along X there
            Self::Unreal => Space::from_axes(DVec3::Y, DVec3::Z, DVec3::X, 0.01),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Up {
    Y,
    Z,
}

/// What is known about the coordinates of a file, apart from its format. Everything else is as
/// usual for the format.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layout {
    pub app: Option<App>,
    pub up: Option<Up>,
    /// Length of one unit in metres.
    pub unit: Option<f64>,
}

impl Layout {
    /// The coordinates for a new file.
    pub(crate) fn of_new(self, format: Format) -> Result<Space, IoError> {
        if !format.has_fixed_space() {
            let space = self.app.map(|app| app.space(format));
            return Ok(self.with_details(space.unwrap_or(format.space())));
        }
        if self.up.is_some() || self.unit.is_some() {
            return Err(IoError::new(
                "the format itself defines the axes and the unit, leave 'up' and 'unit' out",
            ));
        }
        Ok(format.space())
    }

    /// The coordinates of an existing file. Its importer has found the given ones, which are the
    /// usual ones if the file does not tell.
    pub(crate) fn of_file(self, format: Format, found: Space) -> Space {
        let space = match self.app {
            Some(app) if !format.tells_space() => app.space(format),
            // The file knows better, but not where the front is
            Some(App::Unreal) if !format.has_fixed_space() && found.is_z_up() => {
                App::Unreal.space(format).with_unit(found.unit())
            }
            _ => found,
        };
        self.with_details(space)
    }

    fn with_details(self, space: Space) -> Space {
        let unit = self.unit.unwrap_or(space.unit());
        match self.up {
            Some(Up::Y) if space.is_z_up() => Space::y_up(unit),
            Some(Up::Z) if !space.is_z_up() => Space::z_up(unit),
            _ => space.with_unit(unit),
        }
    }
}

impl Format {
    /// The coordinates that files of this format usually have.
    pub(crate) fn space(self) -> Space {
        match self {
            Self::Obj | Self::Gltf | Self::Glb => Space::CLAI,
            Self::Usd | Self::Usda | Self::Usdc | Self::Usdz => Space::CLAI,
            // Programs such as Maya count in centimetres and would give each object a scale
            // otherwise. Some do not look at the unit of a file and expect them.
            Self::Fbx | Self::Dae => Space::y_up(0.01),
            // The format has neither, but most programs expect Z up
            Self::Ply => Space::z_up(1.0),
            // Programs for 3D printing expect millimetres, and not all of them look at the unit
            // that a 3MF file has
            Self::Stl | Self::ThreeMf => Space::z_up(0.001),
        }
    }

    /// Whether the format itself defines the coordinates, or at least all programs expect the
    /// same.
    fn has_fixed_space(self) -> bool {
        matches!(self, Self::Gltf | Self::Glb | Self::ThreeMf)
    }

    /// Whether a file says which coordinates it has.
    fn tells_space(self) -> bool {
        !matches!(self, Self::Obj | Self::Stl | Self::Ply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: Layout = Layout {
        app: None,
        up: None,
        unit: None,
    };

    fn for_app(app: App) -> Layout {
        Layout {
            app: Some(app),
            ..NOTHING
        }
    }

    #[test]
    fn details_count_more_than_the_program() {
        let fbx = |layout: Layout| layout.of_new(Format::Fbx).unwrap();
        assert_eq!(fbx(NOTHING), Space::y_up(0.01));
        let blender = for_app(App::Blender);
        assert_eq!(fbx(blender), Space::z_up(1.0));
        let unit = Some(0.0254);
        assert_eq!(fbx(Layout { unit, ..blender }), Space::z_up(0.0254));
        let up = Some(Up::Y);
        assert_eq!(fbx(Layout { up, ..blender }), Space::CLAI);
        // The front stays where the program wants it
        let (unreal, up) = (for_app(App::Unreal), Some(Up::Z));
        assert_eq!(fbx(Layout { up, ..unreal }), fbx(unreal));
    }

    #[test]
    fn some_formats_have_only_one_layout() {
        let glb = |layout: Layout| layout.of_new(Format::Glb);
        assert_eq!(glb(for_app(App::Unreal)), Ok(Space::CLAI));
        let (up, unit) = (Some(Up::Z), Some(0.01));
        assert!(glb(Layout { up, ..NOTHING }).is_err());
        assert!(glb(Layout { unit, ..NOTHING }).is_err());
        // But a file may have been written with a wrong one
        let found = Layout { unit, ..NOTHING }.of_file(Format::Glb, Space::CLAI);
        assert_eq!(found, Space::y_up(0.01));
    }

    #[test]
    fn files_know_better_than_their_program() {
        let found = Space::y_up(0.0254);
        let fbx = |app, found| for_app(app).of_file(Format::Fbx, found);
        assert_eq!(fbx(App::Blender, found), found);
        assert_eq!(fbx(App::Unreal, found), found);
        // No file tells where the front is
        let unreal = App::Unreal.space(Format::Fbx);
        assert_eq!(fbx(App::Unreal, Space::z_up(0.01)), unreal);
        let obj = for_app(App::Maya).of_file(Format::Obj, Space::CLAI);
        assert_eq!(obj, Space::y_up(0.01));
    }

    #[test]
    fn names_belong_to_programs() {
        assert_eq!(App::of("blender"), Some(App::Blender));
        assert_eq!(App::of("unreal"), Some(App::Unreal));
        assert!(App::NAMES.iter().all(|name| App::of(name).is_some()));
        assert_eq!(App::of("paint"), None);
    }
}
