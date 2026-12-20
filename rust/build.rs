use std::env;
use std::path::Path;

fn find_resource_compiler() -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    let candidates = [
        "windres.exe",
        "windres",
        "x86_64-w64-mingw32-windres.exe",
        "x86_64-w64-mingw32-windres",
        "rc.exe",
    ];
    for dir in env::split_paths(&path_var) {
        for candidate in &candidates {
            let full: &Path = &dir.join(candidate);
            if full.is_file() {
                return true;
            }
        }
    }
    false
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    println!("cargo:rerun-if-env-changed=PATH");

    if find_resource_compiler() {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../assets/icon.ico");
        res.set("FileDescription", "Oz Complex Word Translator");
        res.set("ProductName", "Oz Complex Word Translator");
        res.set("CompanyName", "Mt-bite");
        res.set("FileVersion", "1.0.0");
        res.set("ProductVersion", "1.0.0");
        res.set("LegalCopyright", "MIT");
        res.compile().expect("failed to compile Windows resources");
    } else {
        println!("cargo:warning=windres/rc not found; skipping icon/VERSIONINFO embed");
    }
}
