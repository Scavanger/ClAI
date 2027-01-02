//! What a format cannot store although the objects have it.

use crate::Format;
use crate::materials;
use crate::vertices::has_layer;
use clai_mesh::{Domain, Mesh, attr};
use clai_scene::{NodeId, Scene};

/// What a format stores apart from the shape.
struct Keeps {
    hierarchy: bool,
    names: bool,
    materials: bool,
    uvs: bool,
    normals: bool,
    colors: bool,
}

impl Format {
    fn keeps(self) -> Keeps {
        let all = Keeps {
            hierarchy: true,
            names: true,
            materials: true,
            uvs: true,
            normals: true,
            colors: true,
        };
        match self {
            Self::Gltf | Self::Glb | Self::Fbx | Self::Dae => all,
            Self::Usd | Self::Usda | Self::Usdc | Self::Usdz => all,
            Self::Obj => Keeps {
                hierarchy: false,
                colors: false,
                ..all
            },
            Self::Ply => Keeps {
                hierarchy: false,
                names: false,
                materials: false,
                ..all
            },
            // The parts of an object stay together, which is enough for 3D printing
            Self::ThreeMf => Keeps {
                uvs: false,
                normals: false,
                colors: false,
                ..all
            },
            Self::Stl => Keeps {
                hierarchy: false,
                names: false,
                materials: false,
                uvs: false,
                normals: false,
                colors: false,
            },
        }
    }
}

/// Tells what of the objects, which include everything below them, is not in the file. Tags and
/// faces with more than three corners are not mentioned, because almost every shape has some.
pub fn describe(scene: &Scene, nodes: &[NodeId], format: Format) -> Option<String> {
    let keeps = format.keeps();
    let all = || nodes.iter().filter_map(|&id| scene.node(id).ok());
    let meshes = || all().filter_map(|node| node.mesh()).map(|mesh| &**mesh);
    let has = |layer: &str| meshes().any(|mesh| has_layer(mesh, layer));
    let has_creases = |mesh: &Mesh| {
        let creases = mesh.attrs(Domain::Edge).get::<f64>(attr::CREASE);
        creases.is_some_and(|creases| mesh.edges().any(|e| creases[e.index()] > 0.0))
    };
    let lost = [
        (
            !keeps.names && all().filter(|node| node.mesh().is_some()).count() > 1,
            "separate objects",
        ),
        (
            !keeps.hierarchy
                && keeps.names
                && all().any(|node| {
                    let parent = node.parent();
                    parent.is_some_and(|parent| nodes.contains(&parent))
                }),
            "the hierarchy",
        ),
        (
            !keeps.materials && meshes().any(materials::has_any),
            "materials",
        ),
        (!keeps.uvs && has(attr::UV0), "texture coordinates"),
        (!keeps.normals && has(attr::NORMAL), "custom normals"),
        (!keeps.colors && has(attr::COLOR), "colours"),
        (meshes().any(has_creases), "creases for a subdivision"),
    ];
    let lost = lost.into_iter().filter(|(is_lost, _)| *is_lost);
    let lost: Vec<&str> = lost.map(|(_, what)| what).collect();
    (!lost.is_empty()).then(|| format!("the format cannot store {}", lost.join(", ")))
}
