//! Declarations matching `vendor/xatlas_c.h`.

use std::ffi::{c_int, c_void};

#[repr(C)]
pub struct Chart {
    pub face_array: *mut u32,
    pub atlas_index: u32,
    pub face_count: u32,
    pub kind: c_int,
    pub material: u32,
}

#[repr(C)]
pub struct Vertex {
    pub atlas_index: i32,
    pub chart_index: i32,
    pub uv: [f32; 2],
    pub xref: u32,
}

#[repr(C)]
pub struct Mesh {
    pub chart_array: *mut Chart,
    pub index_array: *mut u32,
    pub vertex_array: *mut Vertex,
    pub chart_count: u32,
    pub index_count: u32,
    pub vertex_count: u32,
}

#[repr(C)]
pub struct Atlas {
    pub image: *mut u32,
    pub meshes: *mut Mesh,
    pub utilization: *mut f32,
    pub width: u32,
    pub height: u32,
    pub atlas_count: u32,
    pub chart_count: u32,
    pub mesh_count: u32,
    pub texels_per_unit: f32,
}

#[repr(C)]
pub struct MeshDecl {
    pub vertex_position_data: *const c_void,
    pub vertex_normal_data: *const c_void,
    pub vertex_uv_data: *const c_void,
    pub index_data: *const c_void,
    pub face_ignore_data: *const bool,
    pub face_material_data: *const u32,
    pub face_vertex_count: *const u8,
    pub vertex_count: u32,
    pub vertex_position_stride: u32,
    pub vertex_normal_stride: u32,
    pub vertex_uv_stride: u32,
    pub index_count: u32,
    pub index_offset: i32,
    pub face_count: u32,
    pub index_format: c_int,
    pub epsilon: f32,
}

pub const INDEX_FORMAT_UINT32: c_int = 1;
pub const ADD_MESH_SUCCESS: c_int = 0;

/// Options are passed as null to use the defaults, so their layout is not needed yet.
#[repr(C)]
pub struct Options {
    _private: [u8; 0],
}

unsafe extern "C" {
    #[link_name = "xatlasCreate"]
    pub fn create() -> *mut Atlas;
    #[link_name = "xatlasDestroy"]
    pub fn destroy(atlas: *mut Atlas);
    #[link_name = "xatlasMeshDeclInit"]
    pub fn mesh_decl_init(decl: *mut MeshDecl);
    #[link_name = "xatlasAddMesh"]
    pub fn add_mesh(atlas: *mut Atlas, decl: *const MeshDecl, mesh_count_hint: u32) -> c_int;
    #[link_name = "xatlasGenerate"]
    pub fn generate(atlas: *mut Atlas, chart: *const Options, pack: *const Options);
}
