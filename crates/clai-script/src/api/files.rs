//! Functions that read and write files.

use crate::call::{Call, Fail, PendingFile, Ret, State};
use crate::faults;
use crate::registry::{Func, Kind, On, Options, Param, Topic};
use clai_io::{FileAccess, Format, IoError, OutputFile};
use clai_scene::{NodeId, Scene};
use std::path::Path;

pub const TOPIC: Topic = Topic {
    name: "files",
    doc: "Read and write .glb, .gltf, .obj, .fbx, .usd, .usda, .usdc, .usdz, .dae, .stl, .ply and .3mf files below the working directory.",
    is_special: false,
    example: "",
    funcs: FUNCS,
};

/// More faults are only shown by an inspection.
const MAX_FAULTS: usize = 3;

const PATH: Param = Param::required("path", Kind::Text, "file name with extension");

const FUNCS: &[Func] = &[
    Func {
        on: On::Global,
        name: "export",
        params: &[
            PATH,
            Param::optional(
                "objects",
                Kind::Objects,
                "objects to export with everything below them, all if missing",
            ),
        ],
        options: Options::NONE,
        returns: "",
        doc: "Writes objects to a file. Existing files are replaced, but only if the whole \
              script succeeds. OBJ keeps faces of any size and their tags as groups, but no \
              hierarchy. glTF keeps the hierarchy, but only triangles. FBX, USD and DAE keep both. STL and 3MF are for 3D \
              printing, in millimetres with Z up. PLY keeps one mesh with colours.",
        example: r#"local crate = box("crate", 1)
export("crate.glb")
export("models/crate.obj", {crate})"#,
        run: export,
    },
    Func {
        on: On::Global,
        name: "import",
        params: &[PATH],
        options: Options::NONE,
        returns: "object",
        doc: "Adds the content of a file and returns the new object. Several objects are put \
              into a group with the name of the file. Names that already exist get a number. \
              Names of materials become face tags such as mat.wood.",
        example: r#"box("crate", 1)
export("crate.obj")
print(import("crate.obj"):tags().faces.side)"#,
        run: import,
    },
];

fn access(state: &State) -> Result<&FileAccess, Fail> {
    let access = state.files.as_ref();
    access.ok_or_else(|| Fail::new("files are not available here"))
}

fn export(call: &mut Call) -> Result<Ret, Fail> {
    let path: String = call.args.get("path")?;
    let scene = &call.state.scene;
    let objects: Option<Vec<NodeId>> = call.args.opt("objects")?;
    let objects = objects.unwrap_or_else(|| scene.children(None));
    let files = convert(call.state, &path, scene, &objects)?;
    write(call.state, &path, files)?;
    warn_about_faults(call.state, &objects);
    Ok(Ret::Nothing)
}

/// The files for some objects of a scene.
pub fn convert(
    state: &State,
    path: &str,
    scene: &Scene,
    objects: &[NodeId],
) -> Result<Vec<OutputFile>, Fail> {
    let format = Format::of(Path::new(path))?;
    let target = access(state)?.new_file(path)?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    Ok(clai_io::export(scene, objects, format, &name)?)
}

/// Writes files once the script has succeeded.
pub fn write(state: &mut State, path: &str, files: Vec<OutputFile>) -> Result<(), Fail> {
    for file in files {
        let shown = Path::new(path).with_file_name(&file.name);
        let shown = shown.to_string_lossy().replace('\\', "/");
        // Checked again, because the name of a second file may lead somewhere else
        let target = access(state)?.new_file(&shown)?;
        state.writes.retain(|other| other.target != target);
        state.writes.push(PendingFile {
            shown,
            target,
            bytes: file.bytes,
        });
    }
    Ok(())
}

/// Tells about faults of objects that are written to a file.
pub fn warn_about_faults(state: &mut State, objects: &[NodeId]) {
    let faults = faults::lines(&state.scene, objects, MAX_FAULTS).into_iter();
    let faults = faults.map(|line| format!("export: {}", line.trim_start_matches("! ")));
    for fault in faults {
        // Usually the same objects are written to several files
        if !state.warnings.contains(&fault) {
            state.warnings.push(fault);
        }
    }
}

fn import(call: &mut Call) -> Result<Ret, Fail> {
    let path: String = call.args.get("path")?;
    let format = Format::of(Path::new(&path))?;
    let state = &mut *call.state;
    let bytes = read(state, &path)?;
    let name = Path::new(&path).file_stem().unwrap_or_default();
    let name = name.to_string_lossy();
    let mut read_other = |other: &str| -> Result<Vec<u8>, IoError> {
        let other = Path::new(&path).with_file_name(other);
        read(state, &other.to_string_lossy()).map_err(|Fail(message)| IoError::new(message))
    };
    // If the file is broken, nothing of it stays in the scene
    let mut scene = state.scene.clone();
    let imported = clai_io::import(&mut scene, format, &name, &bytes, &mut read_other)?;
    let object = match imported.roots[..] {
        [single] => single,
        _ => {
            let group = scene.add(&scene.free_name(&name), None)?;
            for root in imported.roots {
                scene.set_parent(root, Some(group))?;
            }
            group
        }
    };
    state.scene = scene;
    let warnings = imported.warnings.into_iter();
    state
        .warnings
        .extend(warnings.map(|warning| format!("{path}: {warning}")));
    Ok(Ret::Object(object))
}

/// Reads a file, or what the script has exported to it so far.
pub fn read(state: &State, path: &str) -> Result<Vec<u8>, Fail> {
    let access = access(state)?;
    if let Ok(target) = access.new_file(path)
        && let Some(pending) = state.writes.iter().find(|file| file.target == target)
    {
        return Ok(pending.bytes.clone());
    }
    let real = access.existing(path)?;
    std::fs::read(real).map_err(|error| Fail(format!("cannot read '{path}': {error}")))
}
