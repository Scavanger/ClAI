//! `clai doctor`: runs every bundled library once and reports the result.

use std::process::ExitCode;

type Check = fn() -> Result<String, String>;

const CHECKS: [(&str, Check); 6] = [
    ("scripts", clai_script::self_check),
    ("booleans", clai_mesh::self_check),
    ("uv atlas", clai_uv::self_check),
    ("fbx import", clai_io::self_check),
    ("mcp", crate::server::self_check),
    ("renderer", clai_render::self_check),
];

/// Runs all checks and fails if any of them does.
pub fn run() -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    for (name, check) in CHECKS {
        match check() {
            Ok(detail) => println!("ok    {name:<11} {detail}"),
            Err(error) => {
                println!("FAIL  {name:<11} {error}");
                code = ExitCode::FAILURE;
            }
        }
    }
    code
}
