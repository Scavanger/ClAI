//! Safe wrapper around the vendored xatlas library, which splits a triangle mesh
//! into charts and packs them into a texture atlas.

// The only purpose of this crate is to contain the calls into C++.
#![allow(unsafe_code)]

mod ffi;

use std::mem::MaybeUninit;
use std::ptr::{NonNull, null};
use std::slice;

/// A vertex of the unwrapped mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasVertex {
    /// Texture coordinate between 0 and 1.
    pub uv: [f32; 2],
    /// Index of the input vertex this one was made from.
    pub source: u32,
    /// The chart it belongs to. `None` for triangles without an area.
    pub chart: Option<u32>,
}

/// Result of [`unwrap_triangles`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unwrapped {
    pub vertices: Vec<AtlasVertex>,
    /// Three indices into `vertices` per input triangle, in input order.
    pub indices: Vec<u32>,
    pub chart_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnwrapError {
    #[error("the index count must be a multiple of three")]
    IncompleteTriangle,
    #[error("an index points past the last vertex")]
    IndexOutOfRange,
    #[error("the mesh has too many vertices or indices")]
    TooLarge,
    #[error("xatlas rejected the mesh (code {0})")]
    Rejected(i32),
    #[error("xatlas found nothing to unwrap")]
    Empty,
}

struct Atlas(NonNull<ffi::Atlas>);

impl Drop for Atlas {
    fn drop(&mut self) {
        // SAFETY: the pointer comes from `create` and is destroyed only here.
        unsafe { ffi::destroy(self.0.as_ptr()) }
    }
}

/// Unwraps a triangle mesh into a single atlas with default settings.
pub fn unwrap_triangles(positions: &[[f32; 3]], indices: &[u32]) -> Result<Unwrapped, UnwrapError> {
    if !indices.len().is_multiple_of(3) {
        return Err(UnwrapError::IncompleteTriangle);
    }
    let vertex_count = u32::try_from(positions.len()).map_err(|_| UnwrapError::TooLarge)?;
    let index_count = u32::try_from(indices.len()).map_err(|_| UnwrapError::TooLarge)?;
    if indices.iter().any(|&index| index >= vertex_count) {
        return Err(UnwrapError::IndexOutOfRange);
    }

    // SAFETY: `create` has no preconditions.
    let atlas = Atlas(NonNull::new(unsafe { ffi::create() }).ok_or(UnwrapError::Empty)?);

    let mut decl = MaybeUninit::<ffi::MeshDecl>::uninit();
    // SAFETY: `mesh_decl_init` writes every field of the struct it is given.
    let mut decl = unsafe {
        ffi::mesh_decl_init(decl.as_mut_ptr());
        decl.assume_init()
    };
    decl.vertex_position_data = positions.as_ptr().cast();
    decl.vertex_position_stride = size_of::<[f32; 3]>() as u32;
    decl.vertex_count = vertex_count;
    decl.index_data = indices.as_ptr().cast();
    decl.index_count = index_count;
    decl.index_format = ffi::INDEX_FORMAT_UINT32;

    // SAFETY: the declaration describes the two slices exactly, all indices are in
    // range, and xatlas copies the data before `generate` returns, while both slices
    // are still borrowed. Null options select the defaults.
    unsafe {
        let code = ffi::add_mesh(atlas.0.as_ptr(), &decl, 1);
        if code != ffi::ADD_MESH_SUCCESS {
            return Err(UnwrapError::Rejected(code));
        }
        ffi::generate(atlas.0.as_ptr(), null(), null());
    }

    // SAFETY: after `generate` the atlas holds `mesh_count` meshes whose arrays have
    // the stated lengths. They stay valid until `atlas` is dropped.
    unsafe {
        let output = atlas.0.as_ref();
        if output.mesh_count != 1 || output.width == 0 || output.height == 0 {
            return Err(UnwrapError::Empty);
        }
        let mesh = &*output.meshes;
        if mesh.vertex_count == 0 || mesh.index_count == 0 {
            return Err(UnwrapError::Empty);
        }
        let scale = [1.0 / output.width as f32, 1.0 / output.height as f32];
        Ok(Unwrapped {
            vertices: slice::from_raw_parts(mesh.vertex_array, mesh.vertex_count as usize)
                .iter()
                .map(|v| AtlasVertex {
                    uv: [v.uv[0] * scale[0], v.uv[1] * scale[1]],
                    source: v.xref,
                    chart: u32::try_from(v.chart_index).ok(),
                })
                .collect(),
            indices: slice::from_raw_parts(mesh.index_array, mesh.index_count as usize).to_vec(),
            chart_count: mesh.chart_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two triangles folded along a right angle.
    const POSITIONS: [[f32; 3]; 4] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    const INDICES: [u32; 6] = [0, 1, 2, 0, 3, 1];

    #[test]
    fn unwraps_into_unit_square() {
        let result = unwrap_triangles(&POSITIONS, &INDICES).unwrap();
        assert!(result.chart_count >= 1);
        assert_eq!(result.indices.len(), INDICES.len());
        for vertex in &result.vertices {
            assert!((vertex.source as usize) < POSITIONS.len());
            assert!(
                vertex.uv.iter().all(|c| (0.0..=1.0).contains(c)),
                "{vertex:?}"
            );
        }
        let sources: Vec<u32> = result
            .indices
            .iter()
            .map(|&i| result.vertices[i as usize].source)
            .collect();
        assert_eq!(sources, INDICES);
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(
            unwrap_triangles(&POSITIONS, &[0, 1]),
            Err(UnwrapError::IncompleteTriangle)
        );
        assert_eq!(
            unwrap_triangles(&POSITIONS, &[0, 1, 4]),
            Err(UnwrapError::IndexOutOfRange)
        );
    }
}
