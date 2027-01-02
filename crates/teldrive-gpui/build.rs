fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../packaging/icons/teldrive.ico");

    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("../../packaging/icons/teldrive.ico");
            res.set("ProductName", "Teldrive");
            res.set("FileDescription", "Teldrive Desktop");
            res.set("OriginalFilename", "teldrive-gpui.exe");
            res.set("LegalCopyright", "Copyright (c) Teldrive contributors");
            if let Err(err) = res.compile() {
                panic!("Failed to compile Windows icon/version resource: {err}");
            }

            if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
                // Restrict implicit DLL loads to System32; explicit runtime `libloading`
                // calls for `TELDRIVE_MPV_LIB`, exe-dir `libmpv-2.dll`, and PATH are unaffected.
                println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
            }
        }
    }
}
