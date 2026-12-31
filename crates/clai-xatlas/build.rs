//! Compiles the vendored xatlas source into a static library.

fn main() {
    println!("cargo:rerun-if-changed=vendor");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .define("XATLAS_C_API", "1")
        .file("vendor/xatlas.cpp")
        .warnings(false)
        .compile("xatlas");
}
