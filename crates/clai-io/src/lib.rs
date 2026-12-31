//! Importers, exporters and the `.clai` project format.

/// One triangle as ASCII FBX.
const TRIANGLE_FBX: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXVersion: 7400
}
Objects:  {
	Geometry: 1, "Geometry::triangle", "Mesh" {
		Vertices: *9 {
			a: 0,0,0,1,0,0,0,1,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
		GeometryVersion: 124
	}
	Model: 2, "Model::triangle", "Mesh" {
		Version: 232
	}
}
Connections:  {
	C: "OO",2,0
	C: "OO",1,2
}
"#;

/// Reads a tiny FBX file from memory. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let scene = ufbx::load_memory(TRIANGLE_FBX.as_bytes(), ufbx::LoadOpts::default())
        .map_err(|e| format!("ufbx: {e:?}"))?;
    let faces: usize = scene.meshes.iter().map(|mesh| mesh.num_faces).sum();
    if faces == 1 {
        Ok("ufbx".to_owned())
    } else {
        Err(format!("ufbx read {faces} faces instead of 1"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
