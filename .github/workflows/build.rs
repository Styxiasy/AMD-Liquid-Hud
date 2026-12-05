use std::path::Path;

fn main() {
    tauri_build::build();

    let sdk = Path::new("adlx/SDK");

    if sdk.exists() {
        println!("cargo:warning=Building with AMD ADLX provider");

        cc::Build::new()
            .cpp(false)
            .file("adlx_shim/adlx_shim.c")
            .file("adlx/SDK/ADLXHelper/Windows/C/ADLXHelper.c")
            .file("adlx/SDK/Platform/Windows/WinAPIs.c")
            .include("adlx/SDK")
            .include("adlx_shim")
            .flag_if_supported("/MD")
            .compile("adlx_shim");

        println!("cargo:rustc-cfg=has_adlx");
    } else {
        println!("cargo:warning=ADLX SDK not found. GPU sensors fall back to WMI only.");

        cc::Build::new()
            .file("adlx_shim/adlx_stub.c")
            .include("adlx_shim")
            .compile("adlx_shim");
    }
}
