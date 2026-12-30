//! Compiles the liquid glass shaders for Windows targets.

#[cfg(windows)]
#[path = "src/glass/shader_build.rs"]
mod shader_build;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/glass/shader_build.rs");
    println!("cargo:rerun-if-changed=src/glass/shaders");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        shader_build::compile();
    }
}
