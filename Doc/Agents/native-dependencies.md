# Native dependencies and CI

## Libraries

| Library | Used through | Crate |
|---|---|---|
| Luau | `mlua` | `clai-script` |
| Manifold | `manifold3d`, without its `parallel` feature | `clai-mesh` |
| meshoptimizer | `meshopt` | `clai-mesh` |
| ufbx (read only) | `ufbx` | `clai-io` |
| xatlas | vendored source in `crates/clai-xatlas/vendor` | `clai-uv` |

- Building needs a C++ compiler, CMake and Git. The first build needs internet access because Manifold is cloned from GitHub.
- libclang must not become a build requirement. That is why xatlas is vendored with handwritten declarations: the existing Rust wrappers run bindgen during the build. If you change `ffi.rs`, compare it with `vendor/xatlas_c.h`. Do not edit the vendored files.
- `unsafe` is denied in the workspace. Only wrapper crates for native code may allow it.
- Every native library has a `self_check` that `clai doctor` runs. Add one for each new library.

## Static linking on Windows

The executable must run without the Visual C++ redistributable. `.cargo/config.toml` selects the static C++ runtime for Rust and for crates built with `cc`, and passes `cmake/runtime.cmake` to CMake projects. Every native dependency has to use the same runtime; mixing them can cause linker errors. To check the result, list the DLLs of the release build with `dumpbin -dependents`: only Windows system libraries may appear.

## Version constraints

- `wgpu` must have the same major version as the one `egui-wgpu` depends on (30 for egui 0.38), because the preview window shares the renderer. `winit` must have the same version as the one `egui-winit` depends on (0.30).
- The Rust version is pinned in `rust-toolchain.toml`.
- Third-party crates must have a permissive license from the list in `deny.toml`. Extend that list only with other permissive licenses. The fonts of egui are the only exception; their licenses allow programs to contain them.
- `openusd` and `openusd-schemas` contain schema definitions of Pixar's OpenUSD. These are under the Tomorrow Open Source Technology License 1.0, a variant of Apache-2.0 that `cargo-deny` does not see. The texts are in `third-party/` of both crates.
- Every library needs its license text in the release archives. `tools/licenses/collect.py` takes the texts from the crates, and CI fails when a crate has none. Then add the text from its repository to `tools/licenses/texts/` and name it in `TEXTS`. Do the same for C and C++ code that contains code of others, because the script cannot see that. After an update of `manifold3d-sys`, compare `texts/manifold.txt` with the new sources, then raise the version in `REVIEWED`.
- On Linux, winit loads the libraries for X11 and Wayland when the window opens. Building needs none of their development packages, and ClAI starts without them. Keep it that way.

## CI

`.github/workflows/ci.yml` runs format, clippy and `cargo-deny` on Linux, and builds and tests on Windows, Linux and macOS.

- The Linux runners have no graphics adapter and no display, so CI installs lavapipe, Mesa's software Vulkan driver, and runs the tests in the virtual display Xvfb.
- The "Protect main" ruleset on GitHub requires every CI job by name. Update it when you add or rename a job, otherwise a failure does not block a merge. Do not replace this with one summary job that checks `needs.*.result`: that let a macOS job through that never got a runner.
- Sometimes GitHub has no free macOS runner and cancels the job after about 15 minutes without any steps. Rerun it with `gh run rerun <id> --failed`.
- Actions are pinned to commit hashes, with the version as a comment.
- On Linux, CI also runs all scripts in `examples/` and checks the exported glTF files with the Khronos validator in `tools/gltf-check`. Examples therefore have to export a `.glb` file.

## Releases

`.github/workflows/release.yml` runs for tags `v*` and publishes archives for Windows, Linux and both kinds of Mac with checksums. The tag has to match the version in `Cargo.toml`. Each archive contains the program, the examples and the licenses of all libraries in `THIRD-PARTY-LICENSES.txt`. Pull requests that change the workflow or `tools/licenses` build the archives without publishing them.
