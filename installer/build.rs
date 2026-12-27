fn main() {
    println!(
        "cargo:rerun-if-changed=../.cache/native/MPC-BE-1.9.3/src/apps/mplayerc/res/canopy.ico"
    );
    println!("cargo:rerun-if-env-changed=SETUP_PAYLOAD");
    println!("cargo:rerun-if-env-changed=SETUP_MANIFEST");
    if std::env::var_os("CARGO_FEATURE_GUI").is_some() {
        for name in ["SETUP_PAYLOAD", "SETUP_MANIFEST"] {
            let path = std::env::var(name).unwrap_or_else(|_| {
                panic!(
                    "Use installer/Build-Setup.ps1: {name} must identify a verified release payload"
                )
            });
            println!("cargo:rerun-if-changed={path}");
        }
        if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
            // GPUI already embeds its asInvoker / PerMonitorV2 manifest.
            winresource::WindowsResource::new()
                .set_icon("../.cache/native/MPC-BE-1.9.3/src/apps/mplayerc/res/canopy.ico")
                .set("ProductName", "MPC-REDUX Setup")
                .set("FileDescription", "MPC-REDUX Setup")
                .set("CompanyName", "MPC-REDUX")
                .compile()
                .expect("Windows setup resources");
            // MSVC otherwise emits a PDB reference even with Cargo debug = 0.
            if std::env::var("PROFILE").as_deref() == Ok("release") {
                println!("cargo:rustc-link-arg=/DEBUG:NONE");
                println!("cargo:rustc-link-arg=/INCREMENTAL:NO");
            }
        }
    }
}
