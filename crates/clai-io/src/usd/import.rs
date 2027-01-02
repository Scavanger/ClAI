//! Reading USD.

use super::SHAPE;
use super::files::Files;
use crate::space::Space;
use crate::surface::Surface;
use crate::tree::{Above, Tree};
use crate::{Imported, IoError, materials};
use clai_mesh::Mesh;
use clai_mesh::glam::{DAffine3, DMat3, DQuat, DVec2, DVec3};
use clai_scene::{Scene, Transform};
use openusd::sdf::FieldKey;
use openusd::usd::{Attribute, Prim, PrimPredicate, SchemaBase, Stage, TimeCode};
use openusd::{gf, tf};
use openusd_schemas::geom::{
    self, GprimSchema, Interpolation, MeshSchema, Orientation, PointBasedExt, PointBasedSchema,
    PrimvarsAPI, StageMetadata, Subset, SubsetSchema, XformCommonAPI, XformableExt,
};
use openusd_schemas::shade::{BindingCache, MaterialBindingAPI};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const MAX_DEPTH: usize = 200;
/// Animated values are read at the start.
const TIME: TimeCode = TimeCode::EARLIEST;
/// Written by Blender at the data of an object, which is not an object of its own.
const BLENDER_DATA: &str = "userProperties:blender:data_name";

pub fn import(
    scene: &mut Scene,
    name: &str,
    bytes: &[u8],
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, IoError>,
) -> Result<(Imported, Space), IoError> {
    let extension = match bytes {
        [b'P', b'X', b'R', ..] => "usdc",
        [b'P', b'K', ..] => "usdz",
        _ => "usda",
    };
    // Cannot be the name of a file to which another one refers
    let root = format!("<file>.{extension}");
    let files = Files::default();
    files.add(&root, bytes);
    let mut warnings = Vec::new();
    // Files to which the first one refers are only known after it was read
    let (stage, items, left_out) = loop {
        let stage = Stage::builder()
            .schema_registry(openusd_schemas::schema_registry())
            .resolver(files.clone())
            .open(&root)?;
        let mut reader = Reader::default();
        let mut items = Vec::new();
        for prim in stage
            .prim("/")
            .map_err(IoError::new)?
            .filtered_children(SHOWN)?
        {
            items.extend(reader.item(prim, DAffine3::IDENTITY, 0)?);
        }
        if !files.load(read, &mut warnings)? {
            break (stage, items, reader.left_out);
        }
    };

    let mut importer = Importer {
        tree: Tree::new(scene, name),
        meshes: HashMap::new(),
        bindings: BindingCache::default(),
    };
    for item in items {
        importer.add(None, item)?;
    }
    let mut imported = importer.tree.finish()?;
    warnings.append(&mut imported.warnings);
    let counts: Vec<(usize, &str)> = left_out.into_iter().map(|(what, n)| (n, what)).collect();
    warnings.extend(crate::left_out(&counts));
    imported.warnings = warnings;
    Ok((imported, space(&stage)?))
}

/// Everything that is there, also in instances.
const SHOWN: PrimPredicate = PrimPredicate::DEFAULT_PROXIES;

fn space(stage: &Stage) -> Result<Space, IoError> {
    let unit = match geom::stage_meters_per_unit(stage)? {
        unit if unit.is_finite() && unit > 0.0 => unit,
        _ => 0.01,
    };
    let up = stage.up_axis()?;
    Ok(match up.is_some_and(|up| up.as_str() == "Z") {
        true => Space::z_up(unit),
        false => Space::y_up(unit),
    })
}

/// What becomes an object, with everything below it.
struct Item {
    prim: Prim,
    place: Place,
    mesh: Option<geom::Mesh>,
    items: Vec<Item>,
}

/// The transform relative to the parent.
enum Place {
    Parts(Transform),
    Matrix(DAffine3),
}

impl Place {
    fn matrix(&self) -> DAffine3 {
        match self {
            Self::Parts(transform) => transform.to_affine(),
            Self::Matrix(matrix) => *matrix,
        }
    }
}

/// Finds the objects of a file.
#[derive(Default)]
struct Reader {
    left_out: BTreeMap<&'static str, usize>,
}

impl Reader {
    /// `None` if there is no object here or below.
    fn item(&mut self, prim: Prim, above: DAffine3, depth: usize) -> Result<Option<Item>, IoError> {
        if depth > MAX_DEPTH {
            return Err(IoError(format!(
                "objects are nested deeper than {MAX_DEPTH}"
            )));
        }
        let kind = prim.type_name()?;
        let kind = kind.as_ref().map_or("", tf::Token::as_str);
        let left_out = match kind {
            "Material" | "Shader" | "NodeGraph" | "GeomSubset" => return Ok(None),
            "Camera" => Some("cameras"),
            "Cube" | "Sphere" | "Cylinder" | "Cylinder_1" | "Cone" | "Capsule" | "Capsule_1"
            | "Plane" => Some("basic shapes"),
            "BasisCurves" | "NurbsCurves" | "HermiteCurves" => Some("curves"),
            "NurbsPatch" => Some("curved surfaces"),
            "Points" | "PointInstancer" => Some("point clouds"),
            "Skeleton" => Some("skeletons"),
            kind if kind.ends_with("Light") => Some("lights"),
            _ => None,
        };
        // Simplified or helping geometry would be in the same place as the real one
        let purpose = prim.attribute("purpose").get::<tf::Token>()?;
        let is_helper = purpose.is_some_and(|p| matches!(p.as_str(), "proxy" | "guide"));
        let left_out = if is_helper { Some("helpers") } else { left_out };
        if let Some(what) = left_out {
            *self.left_out.entry(what).or_default() += 1;
            return Ok(None);
        }

        let place = place(&prim, above)?;
        let here = above * place.matrix();
        let mut items = Vec::new();
        for child in prim.filtered_children(SHOWN)? {
            items.extend(self.item(child, here, depth + 1)?);
        }
        let mut mesh = match kind {
            "Mesh" => geom::Mesh::from_prim(prim.clone())?,
            _ => None,
        };
        if mesh.is_none()
            && let Some(shape) = items.iter().position(|item| item.is_shape_of(&prim))
        {
            mesh = items.remove(shape).mesh;
        }
        let is_object = matches!(kind, "Xform" | "Mesh") || !items.is_empty();
        Ok(is_object.then_some(Item {
            prim,
            place,
            mesh,
            items,
        }))
    }
}

impl Item {
    /// Whether this is only the mesh of the object above.
    fn is_shape_of(&self, above: &Prim) -> bool {
        let (name, above) = (self.prim.path().name(), above.path().name());
        let (Some(name), Some(above)) = (name, above) else {
            return false;
        };
        // Maya puts a number at the end
        let is_shape = name.contains(SHAPE) && name.replacen(SHAPE, "", 1) == above;
        let is_data = || {
            self.prim
                .attribute(BLENDER_DATA)
                .has_value()
                .unwrap_or(false)
        };
        self.mesh.is_some()
            && self.items.is_empty()
            && self.place.matrix() == DAffine3::IDENTITY
            && (is_shape || is_data())
    }
}

fn place(prim: &Prim, above: DAffine3) -> Result<Place, IoError> {
    let Some(xformable) = geom::Xformable::from_prim(prim.clone())? else {
        return Ok(Place::Matrix(DAffine3::IDENTITY));
    };
    let common = XformCommonAPI::from_prim_unchecked(prim.clone());
    if common.is_compatible()? && !common.resets_xform_stack()? {
        let parts = common.xform_vectors(TIME).map_err(IoError::new)?;
        let rotation = parts.rotation_order.rotation_transform(parts.rotation);
        if parts.pivot == gf::Vec3f::default() {
            return Ok(Place::Parts(Transform {
                translation: DVec3::from_array(parts.translation.into()),
                rotation: DQuat::from_mat3(&affine(rotation).matrix3).normalize(),
                scale: vec3(parts.scale),
            }));
        }
    }
    let matrix = affine(xformable.local_transform(TIME).map_err(IoError::new)?);
    // The object is placed in the scene instead of relative to its parent
    let is_free = xformable.resets_xform_stack()? && above.matrix3.determinant() != 0.0;
    Ok(Place::Matrix(match is_free {
        true => above.inverse() * matrix,
        false => matrix,
    }))
}

/// The rows of a matrix in USD are the columns of one in ClAI.
fn affine(matrix: gf::Mat4d) -> DAffine3 {
    let [a, b, c, _, d, e, f, _, g, h, i, _, x, y, z, _] = matrix.0;
    DAffine3 {
        matrix3: DMat3::from_cols_array(&[a, b, c, d, e, f, g, h, i]),
        translation: DVec3::new(x, y, z),
    }
}

fn vec3(v: gf::Vec3f) -> DVec3 {
    DVec3::new(v.x.into(), v.y.into(), v.z.into())
}

/// Where a mesh is stored, and the names of its materials.
type Source = (Vec<String>, Vec<Option<String>>);

struct Importer<'a> {
    tree: Tree<'a>,
    /// Several objects can share a mesh.
    meshes: HashMap<Source, Option<Arc<Mesh>>>,
    bindings: BindingCache,
}

/// Values of a mesh, which belong to its corners in one of several ways.
struct Layer<T> {
    values: Vec<T>,
    interpolation: Interpolation,
}

impl<T: Copy> Layer<T> {
    fn at(&self, face: usize, corner: usize, point: usize) -> Option<T> {
        let index = match self.interpolation {
            Interpolation::Constant => 0,
            Interpolation::Uniform => face,
            Interpolation::Varying | Interpolation::Vertex => point,
            Interpolation::FaceVarying => corner,
        };
        self.values.get(index).copied()
    }
}

/// A name from the program that wrote the file, if it is not allowed in USD.
fn name(prim: &Prim) -> Result<String, IoError> {
    let shown = prim.metadata::<String>(FieldKey::DisplayName.as_str())?;
    let shown = shown.filter(|name| !name.trim().is_empty());
    Ok(shown.unwrap_or_else(|| prim.path().name().unwrap_or_default().to_owned()))
}

impl Importer<'_> {
    fn add(&mut self, above: Option<Above>, item: Item) -> Result<(), IoError> {
        let name = self.tree.free_name(Some(&name(&item.prim)?));
        let mesh = match &item.mesh {
            Some(mesh) => self.mesh(mesh, &name)?,
            None => None,
        };
        let id = match item.place {
            Place::Parts(transform) => self.tree.add_at(above, &name, transform, mesh)?,
            Place::Matrix(matrix) => self.tree.add(above, &name, matrix, mesh)?,
        };
        for below in item.items {
            self.add(Some(id), below)?;
        }
        Ok(())
    }

    /// The name of the material of a mesh or of some of its faces.
    fn material(&mut self, prim: &Prim) -> Result<Option<String>, IoError> {
        let api = MaterialBindingAPI::from_prim_unchecked(prim.clone());
        let binding = api.resolve_binding("", true, &mut self.bindings)?;
        let Some(binding) = binding else {
            return Ok(None);
        };
        let material = prim.stage().prim(binding.material_path().clone());
        Ok(Some(name(&material.map_err(IoError::new)?)?))
    }

    /// `None` if the mesh has no faces.
    fn mesh(&mut self, mesh: &geom::Mesh, name: &str) -> Result<Option<Arc<Mesh>>, IoError> {
        let prim = mesh.prim();
        let mut names = vec![self.material(prim)?];
        let mut parts: Vec<Vec<i32>> = Vec::new();
        for subset in Subset::all(mesh)? {
            let kind = subset.element_type_attr().get::<tf::Token>()?;
            if kind.is_some_and(|kind| kind.as_str() == "face") {
                names.push(self.material(subset.prim())?);
                let faces = subset.indices_attr().get_at::<Vec<i32>>(TIME)?;
                parts.push(faces.unwrap_or_default());
            }
        }
        let source = (sources(prim)?, names);
        if let Some(known) = self.meshes.get(&source) {
            return Ok(known.clone());
        }
        let surface = surface(mesh, &source.1, &parts);
        let surface = surface.map_err(|IoError(message)| IoError(format!("{name}: {message}")))?;
        let built = surface.into_mesh(name, &mut self.tree.imported.warnings)?;
        let built = (built.face_count() > 0).then(|| Arc::new(built));
        self.meshes.insert(source, built.clone());
        Ok(built)
    }
}

/// Where the values of a mesh come from. Objects with the same places share the mesh.
fn sources(prim: &Prim) -> Result<Vec<String>, IoError> {
    let mut sources = Vec::new();
    for attribute in prim.authored_attributes()? {
        let is_own = ["xformOp", "userProperties:", "visibility", "purpose"];
        if is_own
            .iter()
            .any(|start| attribute.name().starts_with(start))
        {
            continue;
        }
        if let Some(site) = attribute.property_stack()?.first() {
            let layer = site.layer.identifier();
            sources.push(format!("{layer} {}", site.path.as_str()));
        }
    }
    Ok(sources)
}

fn values<T>(attribute: &Attribute) -> Result<Vec<T>, IoError>
where
    Vec<T>: openusd::vt::FromValue<Error: Into<openusd::Error>>,
{
    Ok(attribute.get_at::<Vec<T>>(TIME)?.unwrap_or_default())
}

fn surface(
    mesh: &geom::Mesh,
    names: &[Option<String>],
    parts: &[Vec<i32>],
) -> Result<Surface, IoError> {
    let points = values::<gf::Vec3f>(&mesh.points_attr())?;
    let counts = values::<i32>(&mesh.face_vertex_counts_attr())?;
    let indices = values::<i32>(&mesh.face_vertex_indices_attr())?;
    geom::Mesh::validate_topology(&indices, &counts, points.len()).map_err(IoError::new)?;
    if counts.iter().any(|count| *count < 0) {
        return Err(IoError::new("a face has less than no corners"));
    }
    let holes = values::<i32>(&mesh.hole_indices_attr())?;
    let is_left = mesh.orientation_attr().get::<Orientation>()? == Some(Orientation::LeftHanded);
    let normals = normals(mesh)?;
    let (uvs, colors, alphas) = primvars(mesh.prim())?;
    let mut material_of = vec![names.first().and_then(Option::as_ref); counts.len()];
    for (name, faces) in names.iter().skip(1).zip(parts) {
        for &face in faces {
            let material = usize::try_from(face)
                .ok()
                .and_then(|f| material_of.get_mut(f));
            if let Some(material) = material {
                *material = name.as_ref();
            }
        }
    }

    let mut surface = Surface::default();
    surface.polygons.points = points.into_iter().map(vec3).collect();
    let mut start = 0;
    for (face, &count) in counts.iter().enumerate() {
        let mut corners: Vec<usize> = (start..start + count as usize).collect();
        start += count as usize;
        if holes.contains(&(face as i32)) {
            continue;
        }
        if is_left {
            corners.reverse();
        }
        let number = surface
            .polygons
            .face(corners.iter().map(|&c| indices[c] as u32));
        for c in corners {
            let point = indices[c] as usize;
            let normal = normals.as_ref().and_then(|layer| layer.at(face, c, point));
            surface.normals.push(normal.map(vec3));
            let uv = uvs.as_ref().and_then(|layer| layer.at(face, c, point));
            let uv = uv.map(|uv| DVec2::new(uv.x.into(), uv.y.into()));
            surface.uvs.push(uv);
            let color = colors.as_ref().and_then(|layer| layer.at(face, c, point));
            let alpha = alphas.as_ref().and_then(|layer| layer.at(face, c, point));
            let alpha = f64::from(alpha.unwrap_or(1.0));
            surface
                .colors
                .push(color.map(|color| vec3(color).extend(alpha)));
        }
        if let Some(tag) = material_of[face].and_then(|name| materials::tag(name)) {
            surface.tag(&tag, number);
        }
    }
    Ok(surface)
}

fn normals(mesh: &geom::Mesh) -> Result<Option<Layer<gf::Vec3f>>, IoError> {
    // Programs calculate the normals of rounded meshes themselves
    let scheme = mesh.subdivision_scheme_attr().get::<tf::Token>()?;
    if scheme.is_some_and(|scheme| scheme.as_str() != "none") {
        return Ok(None);
    }
    if let Some(layer) = primvar(mesh.prim(), "normals")? {
        return Ok(Some(layer));
    }
    let values = values::<gf::Vec3f>(&mesh.normals_attr())?;
    let interpolation = mesh.normals_interpolation()?;
    Ok((!values.is_empty()).then_some(Layer {
        values,
        interpolation,
    }))
}

/// `None` if there are no such values or if they have another type.
fn primvar<T>(prim: &Prim, name: &str) -> Result<Option<Layer<T>>, IoError>
where
    Vec<T>: openusd::vt::FromValue<Error: Into<openusd::Error>>,
{
    let primvar = PrimvarsAPI::from_prim_unchecked(prim.clone()).primvar(name);
    let primvar = primvar.map_err(IoError::new)?;
    let values = primvar.flattened::<Vec<T>>(TIME).map_err(IoError::new)?;
    let Some(values) = values else {
        return Ok(None);
    };
    Ok(Some(Layer {
        values,
        interpolation: primvar.interpolation()?,
    }))
}

/// Texture coordinates, colours and opacity.
type Primvars = (
    Option<Layer<gf::Vec2f>>,
    Option<Layer<gf::Vec3f>>,
    Option<Layer<f32>>,
);

fn primvars(prim: &Prim) -> Result<Primvars, IoError> {
    let mut uvs = primvar(prim, "st")?;
    let mut colors = primvar(prim, "displayColor")?;
    let mut alphas = primvar(prim, "displayOpacity")?;
    // One colour for the whole mesh is only a hint for the preview of a program
    if colors
        .as_ref()
        .is_some_and(|layer: &Layer<_>| layer.interpolation == Interpolation::Constant)
    {
        (colors, alphas) = (None, None);
    }
    for other in PrimvarsAPI::from_prim_unchecked(prim.clone()).primvars_with_authored_values()? {
        let name = other.primvar_name();
        let kind = other.attribute().type_name()?;
        let kind = kind.map(|kind| kind.to_string()).unwrap_or_default();
        match &kind[..] {
            "texCoord2f[]" if uvs.is_none() => uvs = primvar(prim, name)?,
            "color3f[]" if colors.is_none() && name != "displayColor" => {
                colors = primvar(prim, name)?;
            }
            "color4f[]" if colors.is_none() => {
                let layer = primvar::<gf::Vec4f>(prim, name)?;
                if let Some(Layer {
                    values,
                    interpolation,
                }) = layer
                {
                    let alpha = values.iter().map(|color| color.w).collect();
                    let color = values.iter().map(|c| [c.x, c.y, c.z].into()).collect();
                    colors = Some(Layer {
                        values: color,
                        interpolation,
                    });
                    alphas = Some(Layer {
                        values: alpha,
                        interpolation,
                    });
                }
            }
            _ => {}
        }
    }
    Ok((uvs, colors, alphas))
}
