//! Build script part: compiles the glass shaders into `OUT_DIR`.

#![allow(
    clippy::panic,
    clippy::expect_used,
    unsafe_code,
    reason = "a build script reports a broken shader by failing the build"
)]

use std::{env, ffi::CString, fs, path::PathBuf, ptr, slice};

use windows::{
    Win32::Graphics::Direct3D::{
        Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCOMPILE_WARNINGS_ARE_ERRORS, D3DCompile},
        ID3DBlob,
    },
    core::PCSTR,
};

/// Shader file, entry point, profile and output name.
const SHADERS: [(&str, &str, &str, &str); 3] = [
    ("blur.hlsl", "blur_vertex", "vs_5_0", "glass_cover_vs.cso"),
    ("blur.hlsl", "blur_fragment", "ps_5_0", "glass_blur_ps.cso"),
    ("glass.hlsl", "glass_fragment", "ps_5_0", "glass_ps.cso"),
];

pub(crate) fn compile() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let folder = env::var_os("KR_GLASS_SHADERS").map_or_else(
        || {
            PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets the crate's folder"))
                .join("src/glass/shaders")
        },
        PathBuf::from,
    );
    for (file, entry, profile, output) in SHADERS {
        let path = folder.join(file);
        let source = fs::read(&path)
            .unwrap_or_else(|error| panic!("reading {} failed: {error}", path.display()));
        let bytes = compile_one(&source, file, entry, profile)
            .unwrap_or_else(|error| panic!("compiling {file} ({entry}) failed:\n{error}"));
        fs::write(out.join(output), bytes)
            .unwrap_or_else(|error| panic!("writing {output} failed: {error}"));
    }
}

fn compile_one(source: &[u8], file: &str, entry: &str, profile: &str) -> Result<Vec<u8>, String> {
    let text = |value: &str| CString::new(value).map_err(|error| error.to_string());
    let (file, entry, profile) = (text(file)?, text(entry)?, text(profile)?);
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: The source, the names and both outputs outlive the call.
    let compiled = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR(file.as_ptr().cast()),
            None,
            None,
            PCSTR(entry.as_ptr().cast()),
            PCSTR(profile.as_ptr().cast()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_WARNINGS_ARE_ERRORS,
            0,
            ptr::from_mut(&mut code),
            Some(ptr::from_mut(&mut errors)),
        )
    };
    match (compiled, code) {
        (Ok(()), Some(code)) => Ok(bytes(&code)),
        (result, _) => Err(errors.map_or_else(
            || format!("{result:?}"),
            |errors| String::from_utf8_lossy(&bytes(&errors)).into_owned(),
        )),
    }
}

fn bytes(blob: &ID3DBlob) -> Vec<u8> {
    // SAFETY: the blob is alive.
    let start = unsafe { blob.GetBufferPointer() };
    // SAFETY: as above.
    let length = unsafe { blob.GetBufferSize() };
    // SAFETY: the blob owns `length` bytes at `start` and outlives this copy.
    unsafe { slice::from_raw_parts(start.cast::<u8>(), length) }.to_vec()
}
