fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.ends_with("windows-gnu") {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        std::fs::write(out.join("libshlwapi.a"), b"!<arch>\n").unwrap();
        println!("cargo:rustc-link-search=native={}", out.display());
    }
    if target.ends_with("windows-msvc") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/taskscope.ico")
            .set("ProductName", "Taskscope")
            .set("FileDescription", "Taskscope")
            .set("LegalCopyright", "Copyright (c) 2026 Tannervibecodes. MIT License.");
        res.compile().expect("failed to embed the Windows resources");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/taskscope.ico");
}
