use std::env;
use std::path::PathBuf;

fn main() {
    let sherpa_root = if let Ok(custom) = env::var("SHERPA_ONNX_DIR") {
        PathBuf::from(custom)
    } else if let Ok(xdg_data) = env::var("XDG_DATA_HOME") {
        PathBuf::from(xdg_data).join("aura/sherpa-onnx")
    } else {
        let home = env::var("HOME").expect("HOME environment variable must be set");
        PathBuf::from(home).join(".local/share/aura/sherpa-onnx")
    };

    let include_dir = sherpa_root.join("include");
    let lib_dir = sherpa_root.join("lib");

    println!("cargo:rerun-if-changed=csrc/sherpa_shim.c");
    println!("cargo:rerun-if-env-changed=SHERPA_ONNX_DIR");
    println!("cargo:rerun-if-env-changed=XDG_DATA_HOME");

    if !include_dir.join("sherpa-onnx/c-api/c-api.h").exists() {
        panic!(
            "Sherpa-ONNX headers not found at {}. Run `./scripts/setup-models.sh` (or `./install.sh`) first.",
            include_dir.display()
        );
    }

    cc::Build::new()
        .file("csrc/sherpa_shim.c")
        .include(&include_dir)
        .opt_level(3)
        .compile("aura_sherpa_shim");

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
    println!("cargo:rustc-link-lib=dylib=sherpa-onnx-c-api");
}
